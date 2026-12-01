// The panel's Decoders tab: "+ Add decoder", a list filtered as the reader types over the wire
// decoders, the decoders that read an analysis here and the preset stacks; each analysis as bound
// as a row, right under the one it reads, with what it has decoded or why nothing, a disclosure to
// its form and its remove; and where each of the sidecar's aliases of decoded items stands. Adding
// and editing open the same form, in place of the rows: each port a channel dropdown with its
// edges, each setting one control with its default beside it, then Reset, Cancel and Save, which
// makes the change at once. Every word of decoding comes from the decode worker's answers, which
// also say why a change was refused; the tab sets its own controls' words.

import type { Analysis } from "../annotations.ts";
import type { Aliases, Analyses, AnalysisInfo, Change, Progress, Ranked, SettingInfo } from "../decode/protocol.ts";
import { el } from "./dom.ts";
import { Menu, Picker, type Choice } from "./menu.ts";

/** What the tab asks of the view it sits in. */
export interface DecodersHost {
  /** The analyses as bound, the aliases, and each pass's progress, as last told. */
  decoding(): { readonly analyses: Analyses | null; readonly aliases: Aliases | null; readonly progress: readonly Progress[] };
  /** Makes a change: answered once it is made, or refused with why in the analyses' `refused`. */
  change(change: Change): Promise<void>;
  /** Every analysis on the recording's settings, the reader's kept, or back on the reader's. */
  useRecordingAll(on: boolean): Promise<void>;
  /** `choices` ranked against `typed`, as every filtered list ranks them. */
  rank(typed: string, choices: readonly string[]): Promise<Ranked>;
  /** What a list or a menu of the panel's stays inside: the view. */
  boundary(): Element | null;
}

/** How far an analysis stacked on another sits in from it, CSS pixels. */
const INDENT = 12;
const USE = ["Use the recording's settings", "Use my settings"] as const;

export const DECODERS_CSS = `
.panel .decoders-bar { display: flex; align-items: center; gap: 6px; padding-bottom: 4px; }
.panel .decoders-bar .status { flex: 1 1 0; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  color: var(--ink-2, GrayText); }
.panel .decoders-bar button { flex: none; }
.panel .analysis { display: flex; align-items: baseline; gap: 8px; }
.panel .analysis .open { border: 0; padding: 0 2px; min-height: 0; font-weight: 600; flex: none; max-width: 50%; overflow: hidden;
  text-overflow: ellipsis; white-space: nowrap; text-align: start; }
.panel .analysis .said { flex: 1 1 auto; min-width: 0; }
.panel .analysis .remove { border: 0; padding: 0 4px; min-height: 0; flex: none; }
.panel .line { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.panel .line.wraps { white-space: normal; overflow-wrap: anywhere; }
.panel .section { font-weight: 600; padding-top: 4px; }
.panel .form { padding: 2px 0 6px; }
.panel .form .title { font-weight: 600; }
.panel .form .grid { grid-template-columns: max-content minmax(0, 1fr); align-items: baseline; row-gap: 4px; }
.panel .form select, .panel .form input { font: inherit; max-width: 100%; box-sizing: border-box; }
.panel .form input[type=text] { font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums;
  padding: 2px 4px; border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--page, Canvas); color: inherit; }
.panel .form input[aria-invalid=true] { outline: 1px solid var(--attention-ink, CanvasText); }
.panel .form .setting { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; }
.panel .form .default { color: var(--ink-2, GrayText); }
.panel .form label.differs { color: var(--ink, CanvasText); }
.panel .form .about { flex-basis: 100%; color: var(--ink-2, GrayText); font-size: 12px; line-height: 16px; }
.panel .form .rows-of { display: grid; gap: 2px; }
.panel .form .rows-of .typed { display: flex; gap: 4px; align-items: baseline; }
.panel .form .rows-of button { min-height: 22px; padding: 0 7px; }
.panel .form .buttons { display: flex; gap: 6px; justify-content: flex-end; padding-top: 6px; }
`;

const button = (word: string, key: string, click: (e: MouseEvent) => void): HTMLButtonElement => {
  const b = el("button", null, word);
  b.type = "button";
  b.dataset.key = key;
  b.addEventListener("click", click);
  return b;
};

/** A pass's progress as the tab says it: decoded, or how far, with the items so far. */
function pass(p: Progress | undefined): string {
  const items = (p?.items ?? 0).toLocaleString("en-US");
  return p?.done === null || p?.done === undefined ? `decoded: ${items} items` : `decoding, ${Math.floor(p.done * 100)} %: ${items} items so far`;
}

/** What an analysis's row says: what it decoded, or why it may decode nothing while it has none. */
const said = (p: Progress | undefined, whyNone: string | null): string => ((p?.items ?? 0) === 0 && whyNone ? whyNone : pass(p));

/** A port's choices: each channel by name, with its edges in all where they are known. */
const channelOptions = (a: Analyses): HTMLOptionElement[] =>
  a.channels.map((c, k) => {
    const n = a.edges[k];
    return new Option(n === null || n === undefined ? c : `${c} (${n.toLocaleString("en-US")} ${n === 1 ? "edge" : "edges"})`, c);
  });

/** A setting's value or default as the form says it: a flag on or off, a list's rows by commas. */
function words(v: unknown): string {
  if (typeof v === "boolean") return v ? "on" : "off";
  if (Array.isArray(v)) return v.length === 0 ? "none" : v.map(String).join(", ");
  return v === null || v === undefined ? "" : String(v);
}

const find = (root: ParentNode, key: string) => [...root.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === key) ?? null;

/** What can be added, as the "+" list offers it: its words, and what picking it opens. */
interface Addable {
  /** Stays the same while what it adds does, so a recent pick is found again. */
  readonly id: string;
  readonly label: string;
  readonly hint?: string;
  readonly title: string;
  readonly tables: readonly Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
}

/** The picks made on this page, the latest first: listed first while nothing is typed. */
const recent: string[] = [];
/** How many recent picks lead the list. */
const RECENT_AT_MOST = 3;

/** The form open in place of the rows: adding `tables`, or editing analysis `analysis`. Each
 * table's ports as chosen, and each setting as the reader gave it, by name, until saved. */
interface Form {
  readonly key: string;
  readonly title: string;
  readonly analysis: number | null;
  readonly tables: Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
  /** By table, each setting the reader gave: a flag, a name, or text as typed. */
  readonly given: Record<string, unknown>[];
  /** Where editing, the ports as bound, to tell the ones moved. */
  readonly bound: Readonly<Record<string, string | null>>;
}

export class DecodersTab {
  readonly #host: DecodersHost;
  /** Draws the tab again where it shows. */
  readonly #redraw: () => void;
  #form: Form | null = null;
  /** The form's control whose value was refused last. */
  #refusedKey: string | null = null;
  /** The control the next drawing focuses, by its key. */
  #focus: string | null = null;
  /** The bar brought into sight once drawn: the Panel button opened the tab on a recording with
   * nothing decoded. */
  #bringAdd = false;
  /** What the tab was last drawn from, the passes' progress aside. */
  #drawn = "";
  /** The tab's scroll as last drawn, and the height it keeps once a form closes, until the panel
   * leaves the tab: a shorter tab at the page's end would have the page scroll, moving the panel. */
  #scroll: HTMLElement | null = null;
  #hold = 0;
  readonly #bar: HTMLElement;
  readonly #status: HTMLElement;
  readonly #add: Picker;
  readonly #more: Menu;

  constructor(host: DecodersHost, redraw: () => void, boundary: () => Element | null) {
    this.#host = host;
    this.#redraw = redraw;
    this.#bar = el("div", "decoders-bar");
    this.#add = new Picker("decoders", "Add a decoder", (typed) => this.#choices(typed), (c) => this.#pick(c), boundary);
    this.#add.say("+ Add decoder");
    this.#add.button.dataset.key = "add";
    this.#more = new Menu(
      "decoders",
      "More for the decoders",
      () => {
        const a = this.#host.decoding().analyses;
        return [
          {
            label: a?.mine ? USE[1] : USE[0],
            // A recording without tables has no settings of its own to go back to.
            disabled: !a || (!a.differs && !a.mine) || (!a.recordingTables && !a.mine),
            run: () => {
              if (a) void this.#act("menu", () => this.#host.useRecordingAll(!a.mine));
            },
          },
        ];
      },
      boundary,
    );
    this.#more.button.dataset.key = "menu";
    // One line whatever it says, so a refusal moves nothing.
    this.#status = el("span", "status");
    this.#status.setAttribute("aria-live", "polite");
    this.#bar.append(this.#add.button, this.#status, this.#more.button);
  }

  /** The tab's lists over the page, for the panel to hold. */
  get lists(): HTMLElement[] {
    return [this.#add.list, this.#more.list];
  }

  closeLists(): void {
    this.#add.close(false);
    this.#more.close(false);
  }

  /** The panel left the tab: it takes its own height again when next drawn. */
  release(): void {
    this.#hold = 0;
    if (this.#scroll) this.#scroll.style.minHeight = "";
  }

  /** What a page's other tables stood for is gone: the form and what was typed in it. */
  reset(): void {
    this.release();
    this.#drawn = "";
    this.#form = null;
    this.#refusedKey = null;
    this.#focus = null;
    this.#bringAdd = false;
    this.closeLists();
  }

  /** The bar brought into sight once it is drawn, with "+ Add decoder". */
  bringAdd(): void {
    this.#bringAdd = true;
  }

  /** The tab drawn afresh into `body`. The control with the focus keeps it, or `fallback` takes
   * it where that control is gone. */
  render(body: HTMLElement, fallback: HTMLElement): void {
    const was = body.querySelector<HTMLElement>(".decoders-scroll");
    const active = (body.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    const focused = this.#focus ?? (active && body.contains(active) ? (active.dataset.key ?? null) : null);
    const caret = active instanceof HTMLInputElement && active.type === "text" ? ([active.selectionStart, active.selectionEnd] as const) : null;
    const scrolled = was?.scrollTop ?? 0;
    const { analyses: a, aliases } = this.#host.decoding();
    // Drawn from the same, it stays as it is: a control the pointer is pressing keeps its element.
    const drawn = JSON.stringify([a, aliases?.lines ?? [], this.#form, this.#refusedKey]);
    if (was && drawn === this.#drawn && this.#focus === null) return;
    this.#drawn = drawn;
    const status = a?.refused ? `Not done: ${a.refused}` : "";
    if (this.#status.textContent !== status) this.#status.textContent = status;
    this.#status.title = status;
    this.#add.button.disabled = !a;
    const scroll = el("div", "scroll decoders-scroll");
    const form = this.#form;
    // Adding, the form stands in place of the rows; editing, it opens under its analysis's row.
    if (form && a && form.analysis === null) scroll.append(this.#formOf(a, form));
    else {
      if (!a) scroll.append(el("p", "note", "Nothing decoded."));
      else if (a.analyses.length === 0) scroll.append(el("p", "note", "Nothing decoded yet: add a decoder with + Add decoder."));
      for (const k of a?.order ?? []) {
        scroll.append(this.#row(a!, k, a!.analyses[k]));
        if (form?.analysis === k) scroll.append(this.#formOf(a!, form));
      }
      // A line each, whatever it says, so a change of state moves nothing.
      const lines = aliases?.lines ?? [];
      if (lines.length > 0) {
        scroll.append(el("div", "section", "Cited"));
        for (const [citation, state] of lines) {
          const s = el("div", "quiet line", state);
          s.title = state;
          scroll.append(el("div", "figures line", citation), s);
        }
      }
    }
    if (this.#hold > 0) scroll.style.minHeight = `${this.#hold}px`;
    this.#scroll = scroll;
    body.replaceChildren(this.#bar, scroll);
    scroll.scrollTop = form?.analysis === null ? 0 : scrolled;
    if (this.#bringAdd) {
      this.#bringAdd = false;
      this.#bar.scrollIntoView({ block: "nearest" });
    }
    this.#focus = null;
    if (focused === null) return;
    // A list's setting by its first row.
    const again = find(body, focused) ?? find(body, `${focused} 0`);
    if (again && !(again as HTMLButtonElement).disabled) {
      again.focus({ preventScroll: true });
      if (caret && again instanceof HTMLInputElement) again.setSelectionRange(caret[0], caret[1]);
    } else fallback.focus({ preventScroll: true });
  }

  /** The passes' progress said again in place: nothing else of the tab changes. */
  progressed(body: HTMLElement): void {
    const progress = this.#host.decoding().progress;
    for (const e of body.querySelectorAll<HTMLElement>("[data-pass]")) {
      const now = said(progress[Number(e.dataset.pass)], e.dataset.whyNone ?? null);
      if (e.textContent !== now) e.textContent = now;
    }
  }

  /** Makes a change from control `key`, which keeps the focus; where it was refused, the form
   * stays open with why. */
  async #act(key: string, make: () => Promise<void>): Promise<void> {
    await make();
    this.#focus = key;
    this.#redraw();
  }

  /** What can be added: each wire decoder, each decoder that reads an analysis here, and each
   * preset stack, with its tables on the recording's channels as a form starts them. */
  #addable(a: Analyses): Addable[] {
    const wire = a.add.wire.map((w) => ({ id: `wire ${a.decoders[w.decoder]?.name ?? w.label}`, label: w.label, title: `Add ${w.label}`, tables: w.tables, settings: w.settings }));
    const fits = a.add.fits.map((f) => {
      const decoder = a.decoders[f.decoder]?.label ?? f.table.decoder;
      const on = a.analyses[f.analysis];
      return { id: `fit ${f.table.decoder} ${on?.id ?? ""}`, label: `${decoder} on ${on?.label ?? ""}`, title: `Add ${decoder} on ${on?.label ?? ""}`, tables: [f.table], settings: [f.settings] };
    });
    const presets = a.add.presets.map((p) => ({ id: `preset ${p.name}`, label: p.name, hint: "a stack", title: `Add ${p.name}`, tables: p.tables, settings: p.settings }));
    return [...wire, ...fits, ...presets];
  }

  /** The "+" list's choices for what was typed: ranked as every filter ranks, or, with nothing
   * typed, the recent picks first. */
  async #choices(typed: string): Promise<Choice[]> {
    const a = this.#host.decoding().analyses;
    const all = a ? this.#addable(a) : [];
    const choice = (x: Addable, matched?: readonly number[]): Choice => ({ id: x.id, label: x.label, hint: x.hint, matched });
    if (typed.trim() === "") {
      const first = recent.flatMap((id) => all.filter((x) => x.id === id));
      return [...first, ...all.filter((x) => !first.includes(x))].map((x) => choice(x));
    }
    const ranked = await this.#host.rank(typed, all.map((x) => x.label));
    return ranked.order.map((k, i) => choice(all[k], ranked.matched[i]));
  }

  /** A pick opens its form, in place of the rows. */
  #pick(c: Choice): void {
    const a = this.#host.decoding().analyses;
    const x = a && this.#addable(a).find((y) => y.id === c.id);
    if (!x) return;
    recent.splice(0, recent.length, c.id, ...recent.filter((id) => id !== c.id).slice(0, RECENT_AT_MOST - 1));
    this.#form = {
      key: c.id,
      title: x.title,
      analysis: null,
      tables: x.tables.map((t) => ({ ...t, inputs: { ...t.inputs }, settings: { ...t.settings } })),
      settings: x.settings,
      given: x.tables.map(() => ({})),
      bound: {},
    };
    this.#refusedKey = null;
    this.#focus = "form first";
    this.#redraw();
  }

  /** Opens analysis `k`'s form, as its ports and settings are bound. */
  #edit(a: Analyses, k: number, info: AnalysisInfo): void {
    const inputs = Object.fromEntries(info.inputs.map(([p, c]) => [p, c]));
    const table: Analysis = { id: info.id, decoder: info.decoder, version: info.version, label: info.label, inputs, settings: {} };
    const bound = Object.fromEntries(info.inputs.flatMap(([p, c]) => (typeof c === "string" ? [[p, c] as const] : [])));
    const decoder = a.decoders.find((d) => d.name === info.decoder && d.version === info.version);
    for (const p of decoder?.ports ?? []) if (!(p.name in bound)) (bound as Record<string, string | null>)[p.name] = null;
    this.#form = { key: `edit ${info.id}`, title: info.label, analysis: k, tables: [table], settings: [info.settings], given: [{}], bound };
    this.#refusedKey = null;
    this.#focus = "form first";
    this.#redraw();
  }

  /** Closes the form, the focus back on what opened it, the tab as tall as it was. */
  #close(): void {
    this.#hold = Math.max(this.#hold, this.#scroll?.getBoundingClientRect().height ?? 0);
    const form = this.#form;
    this.#form = null;
    this.#refusedKey = null;
    this.#focus = form?.analysis !== null && form ? `open ${form.tables[0].id}` : "add";
    this.#redraw();
  }

  /** One analysis's row: its name, which opens its form, what it has decoded or why nothing, and
   * its remove. */
  #row(a: Analyses, k: number, info: AnalysisInfo): HTMLElement {
    let depth = 0;
    for (let up = info.reads; up !== null && up !== undefined && depth < a.analyses.length; up = a.analyses[up]?.reads ?? null) depth++;
    const row = el("div", "analysis");
    row.style.marginLeft = `${depth * INDENT}px`;
    const shown = this.#form?.analysis === k;
    const open = button(`${shown ? "▾" : "▸"} ${info.label}`, `open ${info.id}`, () => (shown ? this.#close() : this.#edit(a, k, info)));
    open.className = "open";
    open.setAttribute("aria-expanded", String(shown));
    open.setAttribute("aria-label", `${info.label}: its ports and settings`);
    const from = info.reads === null ? null : (a.analyses[info.reads]?.label ?? "an analysis");
    // The decoder in words, the worker's on hover.
    open.title = `${info.decoder} decoder, version ${info.version}${from === null ? "" : `, reading ${from}`}`;
    const progress = this.#host.decoding().progress[k];
    const what = el("span", "quiet line said figures", said(progress, info.whyNone));
    what.dataset.pass = String(k);
    if (info.whyNone !== null) what.dataset.whyNone = info.whyNone;
    what.title = `${info.recordSaid}\n${info.record}`;
    const remove = button("×", `remove ${info.id}`, () => void this.#act("add", () => this.#host.change({ remove: k })));
    remove.className = "remove";
    remove.title = "Remove it, and every decoder that reads it";
    remove.setAttribute("aria-label", `Remove ${info.label}`);
    row.append(open, what, remove);
    return row;
  }

  /** The form: its title, and for each table its ports and its settings, then Reset, Cancel and
   * Save. Escape cancels it. */
  #formOf(a: Analyses, form: Form): HTMLElement {
    const box = el("div", "form");
    box.setAttribute("role", "group");
    box.setAttribute("aria-label", form.analysis === null ? form.title : `${form.title}: its ports and settings`);
    if (form.analysis === null) box.append(el("div", "title", form.title));
    const info = form.analysis === null ? null : a.analyses[form.analysis];
    if (info) {
      const from = info.reads === null ? null : (a.analyses[info.reads]?.label ?? "an analysis");
      // The decoder and the record in plain words, the worker's on hover.
      const what = el("div", "quiet line wraps", `${info.decoder} decoder, version ${info.version}${from === null ? "" : `, reading ${from}`}`);
      what.title = `${info.decoder} ${info.version}`;
      const record = el("div", "quiet line wraps", info.recordSaid);
      record.title = `${info.recordSaid}\n${info.record}`;
      box.append(what, record);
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
      if (form.tables.length > 1) box.append(el("div", "section", name));
      const grid = el("div", "grid");
      const reads = Object.values(table.inputs).find((i) => typeof i !== "string");
      if (reads && typeof reads !== "string") {
        const up = form.tables.find((x) => x.id === reads.analysis)?.label ?? a.analyses.find((x) => x.id === reads.analysis)?.label ?? reads.analysis;
        grid.append(el("span", "quiet", "reads"), el("span", null, up));
      } else if (decoder?.wire) {
        for (const p of decoder.ports) {
          const port = el("span", "quiet", p.name);
          if (p.about) port.title = p.about;
          const chosen = table.inputs[p.name];
          const select = keyed(el("select", null), `form ${t} port ${p.name}`) as HTMLSelectElement;
          select.setAttribute("aria-label", `${name}: ${p.name}`);
          const none = new Option("none", "");
          none.disabled = !p.optional;
          select.append(none, ...channelOptions(a));
          select.value = typeof chosen === "string" ? chosen : "";
          select.addEventListener("change", () => {
            const inputs: Record<string, string | { readonly analysis: string }> = { ...table.inputs };
            if (select.value) inputs[p.name] = select.value;
            else delete inputs[p.name];
            form.tables[t] = { ...form.tables[t], inputs };
            this.#focus = select.dataset.key!;
            this.#redraw();
          });
          ready &&= typeof chosen === "string" || p.optional;
          grid.append(port, select);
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
      box.append(grid);
    }
    const buttons = el("div", "buttons");
    const reset = button("Reset", "form reset", () => {
      for (const [t, list] of form.settings.entries()) for (const s of list) form.given[t][s.name] = s.defaultText ?? s.default;
      this.#refusedKey = null;
      this.#focus = "form reset";
      this.#redraw();
    });
    reset.title = "Every setting back to its default";
    const cancel = button("Cancel", "form cancel", () => this.#close());
    const save = button("Save", "form save", () => void this.#save(form));
    save.disabled = !ready;
    buttons.append(reset, cancel, save);
    box.append(buttons);
    box.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      this.#close();
    });
    return box;
  }

  /** Setting `s` of the form's table `t` as one control of its type, at what the reader gave,
   * else its value. */
  #setting(form: Form, t: number, s: SettingInfo, key: string, keyed: (e: HTMLElement, key: string) => HTMLElement): HTMLElement[] {
    const given = form.given[t];
    const has = s.name in given;
    const id = `form-${t}-${s.name}`;
    const named = s.label ?? s.name;
    const invalid = this.#refusedKey === key && !!this.#host.decoding().analyses?.refused;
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
              this.#redraw();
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

  /** Makes the form's change at once: its tables added, or the analysis's moved ports and the
   * settings the reader gave, as one change. Refused, the form stays open and says why. */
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
      change = Object.keys(inputs).length === 0 && Object.keys(values).length === 0 ? null : { edit: { analysis: form.analysis, inputs, values } };
    }
    if (change) await this.#host.change(change);
    if (this.#form !== form) return;
    const refused = this.#host.decoding().analyses?.refused ?? null;
    if (refused === null) {
      this.#close();
      return;
    }
    // The setting it refused a value of, where it was one, marked.
    const which = this.#host.decoding().analyses?.refusedSetting ?? null;
    this.#refusedKey = which ? `form ${which.table} ${which.name}` : null;
    this.#focus = this.#refusedKey ?? "form save";
    this.#redraw();
  }
}
