// The panel's Decoders tab: each analysis as bound, right under the one it reads, with what it
// reads, how far its pass has come, what it takes from the decode record, and its settings, each a
// control of its type; where each of the sidecar's aliases of decoded items stands; and what can
// be added: a wire decoder or a preset stack, each with a form that gives its ports channels, or a
// decoder that reads an analysis here. Every word of decoding comes from the decode worker's
// answers, which also say why a change was refused; the tab sets its own controls' words.

import type { Analysis } from "../annotations.ts";
import type { Aliases, Analyses, AnalysisInfo, Change, Progress, SettingInfo } from "../decode/protocol.ts";
import { el, held } from "./dom.ts";

/** What the tab asks of the view it sits in. */
export interface DecodersHost {
  /** The analyses as bound, the aliases, and each pass's progress, as last told. */
  decoding(): { readonly analyses: Analyses | null; readonly aliases: Aliases | null; readonly progress: readonly Progress[] };
  /** Makes a change: answered once it is made, or refused with why in the analyses' `refused`. */
  change(change: Change): Promise<void>;
  /** Every analysis on the recording's settings, the reader's kept, or back on the reader's. */
  useRecordingAll(on: boolean): Promise<void>;
}

/** How far an analysis stacked on another sits in from it, CSS pixels. */
const INDENT = 12;
const USE = ["Use the recording's settings", "Use my settings"] as const;

export const DECODERS_CSS = `
.panel .decoders-bar { display: flex; align-items: baseline; gap: 10px; padding-bottom: 4px; }
.panel .decoders-bar .status { flex: 1 1 auto; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  color: var(--ink-2, GrayText); }
.panel .analysis { padding-bottom: 8px; }
.panel .analysis .head { display: flex; gap: 10px; align-items: baseline; }
.panel .analysis .name { font-weight: 600; flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.panel .line { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
/* An analysis's own lines wrap where the panel is narrow, as at 390, rather than lose their ends. */
.panel .line.wraps { white-space: normal; overflow-wrap: anywhere; }
.panel .section { font-weight: 600; padding-top: 4px; }
.panel .stepper, .panel .typed { display: inline-flex; gap: 6px; align-items: baseline; }
.panel .stepper button, .panel .typed button, .panel .adding button { min-height: 22px; padding: 0 7px; font-size: 12px; }
.panel .typed input { font: inherit; font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums; }
.panel .typed input[aria-invalid=true] { outline: 1px solid var(--attention-ink, CanvasText); }
.panel .fits { display: flex; flex-direction: column; align-items: start; }
.panel .stacks { flex-direction: column; align-items: start; }
.panel .adding { padding: 4px 0; }
.panel .adding .grid select, .panel .ports select { font: inherit; }
.panel .settings .recorded { margin-left: 8px; color: var(--ink-2, GrayText); font-variant-numeric: tabular-nums; }
.panel .settings dt.differs { color: var(--ink, CanvasText); }
.panel .settings .about { color: var(--ink-2, GrayText); font-size: 12px; line-height: 16px; padding-bottom: 4px; }
`;

const button = (word: string, key: string, click: (e: MouseEvent) => void): HTMLButtonElement => {
  const b = el("button", null, word);
  b.type = "button";
  b.dataset.key = key;
  b.addEventListener("click", click);
  return b;
};

const toggle = (word: string, on: boolean, key: string, click: () => void): HTMLButtonElement => {
  const b = button(word, key, click);
  b.setAttribute("aria-pressed", String(on));
  return b;
};

/** A pass's progress as the tab says it: decoded, or how far, with the items so far. */
function pass(p: Progress | undefined): string {
  const items = (p?.items ?? 0).toLocaleString("en-US");
  return p?.done === null || p?.done === undefined ? `decoded: ${items} items` : `decoding, ${Math.floor(p.done * 100)} %: ${items} items so far`;
}

/** A port's choices: each channel by name, with its edges in all where they are known. */
const channelOptions = (a: Analyses): HTMLOptionElement[] =>
  a.channels.map((c, k) => {
    const n = a.edges[k];
    return new Option(n === null || n === undefined ? c : `${c} (${n.toLocaleString("en-US")} ${n === 1 ? "edge" : "edges"})`, c);
  });

/** A why-none line's visibility: shown while the pass has decoded nothing. */
const none = (p: Progress | undefined): string => ((p?.items ?? 0) === 0 ? "" : "hidden");

/** What holds the Add section's control `key`, nearest first: the line over its group, then the
 * section's heading. */
const holders = (key: string): string[] => (key.startsWith("add fit ") ? ["add fits", "add"] : key.startsWith("add preset ") ? ["add stacks", "add"] : key.startsWith("add ") ? ["add"] : []);

const find = (root: ParentNode, key: string) => [...root.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === key) ?? null;

export class DecodersTab {
  readonly #host: DecodersHost;
  /** Draws the tab again where it shows. */
  readonly #redraw: () => void;
  /** What is being added, its ports given channels in the form, and the control that opened it. */
  #adding: { readonly key: string; tables: Analysis[] } | null = null;
  /** A list's row or a time as typed, by its control's key, until taken in; and what was sent of
   * it last, so the same text isn't sent twice: a drawing that takes the focused input away fires
   * its blur, with the answer to its Enter still out. */
  #typed = new Map<string, string>();
  #sent = new Map<string, string>();
  /** The control whose typed value was refused last. */
  #refusedKey: string | null = null;
  /** A form just opened, which the next drawing brings into sight. */
  #opened = false;
  /** The Add list, which the next drawing that holds it brings into sight: the Panel button opened
   * the tab on a recording with nothing decoded. */
  #bringAdd = false;
  /** A form's analyses just added: the next drawing shows the tab from its top, where they are. */
  #toTop = false;
  /** The control the next drawing keeps where it was on screen, by its key. */
  #anchor: string | null = null;
  /** What the tab was last drawn from, the passes' progress aside. */
  #drawn = "";
  readonly #bar: HTMLElement;
  readonly #use: HTMLButtonElement;
  readonly #status: HTMLElement;

  constructor(host: DecodersHost, redraw: () => void) {
    this.#host = host;
    this.#redraw = redraw;
    this.#bar = el("div", "decoders-bar");
    this.#use = button("", "use", () => {
      const a = this.#host.decoding().analyses;
      if (a) void this.#act("use", () => this.#host.useRecordingAll(!a.mine));
    });
    this.#use.append(held(USE[0], USE));
    // One line whatever it says, so a refusal moves nothing.
    this.#status = el("span", "status");
    this.#status.setAttribute("aria-live", "polite");
    this.#bar.append(this.#use, this.#status);
  }

  /** What a page's other tables stood for is gone: the form and what was typed with it. */
  reset(): void {
    this.#drawn = "";
    this.#adding = null;
    this.#typed.clear();
    this.#sent.clear();
    this.#refusedKey = null;
    this.#anchor = null;
    this.#opened = false;
    this.#bringAdd = false;
    this.#toTop = false;
  }

  /** The Add list brought into sight once it is drawn, on the page and in the tab's scroll. */
  bringAdd(): void {
    this.#bringAdd = true;
  }

  /** The tab drawn afresh into `body`. The control with the focus keeps it, or `fallback` takes
   * it where that control is gone; the control acted on last keeps its place on screen. */
  render(body: HTMLElement, fallback: HTMLElement): void {
    const was = body.querySelector<HTMLElement>(".decoders-scroll");
    const active = (body.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    const focused = active && body.contains(active) ? (active.dataset.key ?? null) : null;
    const caret = active instanceof HTMLInputElement ? ([active.selectionStart, active.selectionEnd] as const) : null;
    const anchor = this.#anchor ?? focused;
    // The control, else what holds it, where the change took it away: an entry with nothing
    // left to add.
    const anchors = anchor ? [anchor, ...holders(anchor)] : [];
    const tops = anchors.map((k) => (was ? (find(was, k)?.getBoundingClientRect().top ?? null) : null));
    const scrolled = was?.scrollTop ?? 0;
    this.#anchor = null;
    const { analyses: a, aliases } = this.#host.decoding();
    // Drawn from the same, it stays as it is: a control the pointer is pressing keeps its element.
    const drawn = JSON.stringify([a, aliases?.lines ?? [], this.#adding, [...this.#typed], this.#refusedKey]);
    if (was && drawn === this.#drawn) return;
    this.#drawn = drawn;
    const words = this.#use.querySelector(".held > span:not(.widest)")!;
    words.textContent = a?.mine ? USE[1] : USE[0];
    this.#use.setAttribute("aria-pressed", String(!!a?.mine));
    this.#use.disabled = !a || (!a.differs && !a.mine);
    // A recording without tables has no settings of its own to go back to.
    this.#use.hidden = !a?.recordingTables && !a?.mine;
    const status = a?.refused ? `Not done: ${a.refused}` : "";
    if (this.#status.textContent !== status) this.#status.textContent = status;
    this.#status.title = status;
    const scroll = el("div", "scroll decoders-scroll");
    if (!a) scroll.append(el("p", "note", "Nothing decoded."));
    else if (a.analyses.length === 0) scroll.append(el("p", "note", "Nothing decoded yet: add a decoder below."));
    for (const k of a?.order ?? []) scroll.append(this.#analysis(a!, k, a!.analyses[k]));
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
    if (a) scroll.append(...this.#add(a));
    body.replaceChildren(this.#bar, scroll);
    scroll.scrollTop = this.#toTop ? 0 : scrolled;
    for (const [i, k] of this.#toTop ? [] : anchors.entries()) {
      const kept = find(scroll, k);
      const top = tops[i];
      if (!kept || top === null) continue;
      scroll.scrollTop += kept.getBoundingClientRect().top - top;
      break;
    }
    this.#toTop = false;
    if (this.#opened) {
      this.#opened = false;
      scroll.querySelector(".adding")?.scrollIntoView({ block: "nearest" });
    }
    const heading = find(scroll, "add");
    if (this.#bringAdd && heading) {
      this.#bringAdd = false;
      // Its foot, then its heading, which wins where the scroll can't hold both.
      scroll.lastElementChild?.scrollIntoView({ block: "nearest" });
      heading.scrollIntoView({ block: "nearest" });
    }
    if (focused === null) return;
    const again = find(body, focused);
    if (again && !(again as HTMLButtonElement).disabled) {
      again.focus({ preventScroll: true });
      if (caret && again instanceof HTMLInputElement) again.setSelectionRange(caret[0], caret[1]);
    } else fallback.focus({ preventScroll: true });
  }

  /** The passes' progress said again in place: nothing else of the tab changes. */
  progressed(body: HTMLElement): void {
    const progress = this.#host.decoding().progress;
    for (const e of body.querySelectorAll<HTMLElement>("[data-pass]")) {
      const said = pass(progress[Number(e.dataset.pass)]);
      if (e.textContent !== said) e.textContent = said;
    }
    for (const e of body.querySelectorAll<HTMLElement>("[data-why-none]")) e.style.visibility = none(progress[Number(e.dataset.whyNone)]);
  }

  /** Makes a change from control `key`: that control keeps its place on screen, and what it typed
   * is let go once taken, or kept, marked, where it was refused. */
  async #act(key: string, make: () => Promise<void>, typed: string | null = null): Promise<void> {
    this.#anchor = key;
    await make();
    if (typed !== null) {
      const refused = this.#host.decoding().analyses?.refused ?? null;
      if (refused === null) {
        this.#typed.delete(typed);
        this.#sent.delete(typed);
      }
      this.#refusedKey = refused === null ? null : typed;
    }
    this.#anchor = key;
    this.#redraw();
  }

  /** One analysis: its name and remove, what it is and reads, its pass, its record line and its
   * settings. */
  #analysis(a: Analyses, k: number, info: AnalysisInfo): HTMLElement {
    let depth = 0;
    for (let up = info.reads; up !== null && up !== undefined && depth < a.analyses.length; up = a.analyses[up]?.reads ?? null) depth++;
    const box = el("div", "analysis");
    box.style.marginLeft = `${depth * INDENT}px`;
    const head = el("div", "head");
    const remove = button("remove", `remove ${info.id}`, () => void this.#act(`remove ${info.id}`, () => this.#host.change({ remove: k })));
    remove.className = "link";
    remove.title = "Remove it, and every decoder that reads it";
    remove.setAttribute("aria-label", `Remove ${info.label}`);
    head.append(el("span", "name", info.label), remove);
    box.append(head);
    const from = info.reads === null ? null : (a.analyses[info.reads]?.label ?? "an analysis");
    // The decoder in words, the worker's on hover.
    const what = el("div", "quiet line wraps", `${info.decoder} decoder, version ${info.version}${from === null ? "" : `, reading ${from}`}`);
    what.title = `${info.decoder} ${info.version}`;
    box.append(what);
    if (info.reads === null) {
      // Each wire port on a chooser of the recording's channels, changed in place.
      const decoder = a.decoders.find((d) => d.name === info.decoder && d.version === info.version);
      const ports = el("dl", "ports");
      for (const p of decoder?.ports ?? []) {
        const name = el("dt", null, p.name);
        if (p.about) name.title = p.about;
        const channel = info.inputs.find(([n]) => n === p.name)?.[1];
        const key = `port ${info.id} ${p.name}`;
        const select = el("select", "figures");
        select.dataset.key = key;
        select.setAttribute("aria-label", `${info.label}: ${p.name}`);
        const none = new Option("none", "");
        none.disabled = !p.optional;
        select.append(none, ...channelOptions(a));
        select.value = typeof channel === "string" ? channel : "";
        select.addEventListener("change", () => void this.#act(key, () => this.#host.change({ input: { analysis: k, port: p.name, channel: select.value || null } })));
        const value = el("dd", null);
        value.append(select);
        ports.append(name, value);
      }
      box.append(ports);
    }
    const progress = el("div", "figures line pass", pass(this.#host.decoding().progress[k]));
    progress.dataset.pass = String(k);
    box.append(progress);
    // Why it may decode nothing, shown while it has decoded none, in a room it keeps.
    if (info.whyNone !== null) {
      const why = el("div", "line wraps", info.whyNone);
      why.dataset.whyNone = String(k);
      why.style.visibility = none(this.#host.decoding().progress[k]);
      box.append(why);
    }
    // One line whatever it says, in plain words; the worker's on hover.
    const record = el("div", "quiet line wraps", info.recordSaid);
    record.title = `${info.recordSaid}\n${info.record}`;
    box.append(record);
    if (info.settings.length > 0) {
      const settings = el("dl", "settings");
      for (const s of info.settings) {
        const name = el("dt", null, s.name);
        const value = el("dd", null);
        value.append(...this.#setting(k, info, s));
        // Where it differs from the recording's tables, their value, or where they don't name this
        // analysis, from its decoder's default; then what it does.
        if (s.recorded !== null || s.byDefault !== null) {
          name.classList.add("differs");
          value.append(el("span", "recorded", s.recorded !== null ? `recording's: ${s.recorded}` : `default: ${s.byDefault}`));
        }
        if (s.about) value.append(el("div", "about", s.about));
        settings.append(name, value);
      }
      box.append(settings);
    }
    return box;
  }

  /** Setting `s` of analysis `k`, as a control of its type. */
  #setting(k: number, info: AnalysisInfo, s: SettingInfo): HTMLElement[] {
    const key = `${info.id} ${s.name}`;
    const set = (value: unknown, from: string, typed: string | null = null) =>
      void this.#act(from, () => this.#host.change({ settings: { analysis: k, values: { [s.name]: value } } }), typed);
    switch (s.type) {
      case "flag": {
        const g = el("div", "choosers");
        for (const [word, v] of [["off", false], ["on", true]] as const) {
          const on = s.value === v;
          g.append(toggle(word, on, `${key} ${word}`, () => !on && set(v, `${key} ${word}`)));
        }
        return [g];
      }
      case "choice": {
        const g = el("div", "choosers");
        for (const name of s.names ?? []) {
          const on = s.value === name;
          g.append(toggle(name, on, `${key} ${name}`, () => !on && set(name, `${key} ${name}`)));
        }
        return [g];
      }
      case "int": {
        const v = typeof s.value === "number" ? s.value : (s.min ?? 0);
        const text = String(s.text ?? v);
        const g = el("span", "stepper");
        const less = button("−", `${key} less`, () => set(v - 1, `${key} less`));
        less.disabled = s.min !== undefined && v <= s.min;
        less.setAttribute("aria-label", `${s.name}: one less`);
        const more = button("+", `${key} more`, () => set(v + 1, `${key} more`));
        more.disabled = s.max !== undefined && v >= s.max;
        more.setAttribute("aria-label", `${s.name}: one more`);
        // As wide as its widest value, so the controls hold their places.
        g.append(less, held(text, s.bounds ?? [text], "figures"), more);
        return [g];
      }
      case "list": {
        const rows = Array.isArray(s.text) ? s.text.map(String) : [];
        const entry = s.entries ?? "#";
        const size = Math.max(4, ...(s.bounds ?? []).map((b) => b.length)) + 1;
        const out: HTMLElement[] = [];
        // Each row, then one more to type a value into, while there is room.
        const n = rows.length + (rows.length < (s.atMost ?? Infinity) ? 1 : 0);
        for (let r = 0; r < n; r++) {
          const typedKey = `${key} ${r}`;
          const line = el("div", "typed");
          line.append(el("span", "quiet", `${entry} ${r}`));
          const input = this.#input(typedKey, rows[r] ?? "", size, `${s.name}: ${entry} ${r}`, (typed) => {
            if (typed.trim() === "" && r >= rows.length) return false;
            const list = [...rows];
            list[r] = typed;
            set(list, typedKey, typedKey);
            return true;
          });
          if (r >= rows.length) input.placeholder = "new";
          line.append(input);
          if (r < rows.length) {
            const remove = button("×", `${typedKey} remove`, () => {
              for (const t of [...this.#typed.keys()]) if (t.startsWith(`${key} `)) this.#typed.delete(t);
              set(rows.filter((_, i) => i !== r), `${key} ${Math.max(0, r - 1)}`);
            });
            remove.title = "Remove this row";
            remove.setAttribute("aria-label", `${s.name}: remove ${entry} ${r}`);
            line.append(remove);
          }
          out.push(line);
        }
        return out;
      }
      case "time": {
        const line = el("div", "typed");
        const typedKey = `${key} 0`;
        line.append(
          this.#input(typedKey, String(s.text ?? ""), 12, s.name, (typed) => {
            set(typed, typedKey, typedKey);
            return true;
          }),
        );
        return [line];
      }
      default:
        return [el("span", "quiet", "not shown here")];
    }
  }

  /** A typed value's input, taken in by `take` on Enter, or as the focus leaves it: what was typed,
   * which stays, and in the input as the tab is drawn again, until taken. One refused is marked. */
  #input(key: string, value: string, size: number, label: string, take: (typed: string) => boolean): HTMLInputElement {
    const input = el("input", "figures");
    input.type = "text";
    input.dataset.key = key;
    input.size = size;
    input.spellcheck = false;
    input.value = this.#typed.get(key) ?? value;
    input.setAttribute("aria-label", label);
    const refused = this.#refusedKey === key && !!this.#host.decoding().analyses?.refused;
    input.setAttribute("aria-invalid", String(refused));
    input.addEventListener("input", () => this.#typed.set(key, input.value));
    // From what was typed, not the input's change event: an input drawn again since holds the typed
    // text without the browser counting it as changed.
    const taking = () => {
      const typed = this.#typed.get(key);
      if (typed === undefined || typed === this.#sent.get(key)) return;
      this.#sent.set(key, typed);
      if (!take(typed)) {
        this.#typed.delete(key);
        this.#sent.delete(key);
      }
    };
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      taking();
    });
    input.addEventListener("blur", taking);
    return input;
  }

  /** What can be added: a wire decoder or a preset, each opening a form under its group that gives
   * its ports channels, or a decoder that reads an analysis here, added at once. */
  #add(a: Analyses): HTMLElement[] {
    const keyed = (e: HTMLElement, key: string) => {
      e.dataset.key = key;
      return e;
    };
    const out: HTMLElement[] = [keyed(el("div", "section", "Add"), "add")];
    const open = (key: string, tables: readonly Analysis[]) => {
      this.#adding = this.#adding?.key === key ? null : { key, tables: tables.map((t) => ({ ...t, inputs: { ...t.inputs } })) };
      this.#opened = this.#adding !== null;
      this.#anchor = key;
      this.#redraw();
    };
    // The form under the group of the toggle that opened it.
    const form = (prefix: string) => (this.#adding?.key.startsWith(prefix) ? [this.#form(a, this.#adding)] : []);
    out.push(el("div", "quiet", "reading the recording's channels"));
    const wires = el("div", "choosers");
    for (const [i, w] of a.add.wire.entries()) {
      const key = `add wire ${i}`;
      wires.append(toggle(w.label, this.#adding?.key === key, key, () => open(key, w.tables)));
    }
    out.push(wires, ...form("add wire "));
    if (a.add.fits.length > 0) {
      out.push(keyed(el("div", "quiet", "reading an analysis here"), "add fits"));
      // One a line: their names hold spaces, and a preset's commas.
      const fits = el("div", "fits");
      for (const [i, f] of a.add.fits.entries()) {
        const key = `add fit ${i}`;
        const word = `${a.decoders[f.decoder]?.label ?? f.table.decoder} on ${a.analyses[f.analysis]?.label ?? ""}`;
        const b = button(word, key, (e) => {
          // A double click's second press, which lands on the entry that closed up under the
          // pointer once the first's went, adds nothing.
          if (e.detail >= 2) return;
          void this.#act(key, () => this.#host.change({ add: [f.table] }));
        });
        b.className = "link";
        fits.append(b);
      }
      out.push(fits);
    }
    if (a.add.presets.length > 0) {
      out.push(keyed(el("div", "quiet", "a whole stack"), "add stacks"));
      const stacks = el("div", "choosers stacks");
      for (const [i, p] of a.add.presets.entries()) {
        const key = `add preset ${i}`;
        stacks.append(toggle(p.name, this.#adding?.key === key, key, () => open(key, p.tables)));
      }
      out.push(stacks, ...form("add preset "));
    }
    return out;
  }

  /** The form that gives each wire port of what is being added a channel: a chooser for each,
   * "none" for an optional one; and add, once every port that needs one has it, and cancel. */
  #form(a: Analyses, adding: { readonly key: string; tables: Analysis[] }): HTMLElement {
    const box = el("div", "adding");
    let ready = true;
    for (const [t, table] of adding.tables.entries()) {
      const decoder = a.decoders.find((d) => d.name === table.decoder && d.version === table.version);
      const stacked = Object.values(table.inputs).some((i) => typeof i !== "string");
      if (!decoder?.wire || stacked) continue;
      const name = table.label ?? decoder.label;
      box.append(el("div", "name", name));
      const grid = el("div", "grid");
      for (const p of decoder.ports) {
        const port = el("span", "quiet", p.name);
        if (p.about) port.title = p.about;
        const chosen = table.inputs[p.name];
        const select = el("select", null);
        select.dataset.key = `form ${t} ${p.name}`;
        select.setAttribute("aria-label", `${name}: ${p.name}`);
        const none = new Option("none", "");
        none.disabled = !p.optional;
        select.append(none, ...channelOptions(a));
        select.value = typeof chosen === "string" ? chosen : "";
        select.addEventListener("change", () => {
          const inputs: Record<string, string | { readonly analysis: string }> = { ...table.inputs };
          if (select.value) inputs[p.name] = select.value;
          else delete inputs[p.name];
          adding.tables[t] = { ...table, inputs };
          this.#anchor = select.dataset.key!;
          this.#redraw();
        });
        ready &&= typeof chosen === "string" || p.optional;
        grid.append(port, select);
      }
      box.append(grid);
    }
    const buttons = el("div", "choosers");
    const add = button("add", "form add", () =>
      void this.#act(adding.key, async () => {
        await this.#host.change({ add: adding.tables });
        if (this.#host.decoding().analyses?.refused !== null) return;
        this.#adding = null;
        this.#toTop = true;
      }),
    );
    add.disabled = !ready;
    const cancel = button("cancel", "form cancel", () => {
      this.#adding = null;
      this.#anchor = adding.key;
      this.#redraw();
    });
    buttons.append(add, cancel);
    box.append(buttons);
    return box;
  }
}
