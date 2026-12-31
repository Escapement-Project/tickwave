// A decoder's form in its sheet: each wire with its channel and a small trace of it, and its
// settings. Of a decoder that is there it acts at once: a choice as it is made, what is typed on
// Enter or as the field is left. One being added is put on as a whole. Every word of decoding comes
// from the decode worker's answers, which also say why a change was refused, except why an analysis
// may decode nothing: that names channels as the view shows them (why-none.ts).

import type { Analysis } from "../annotations.ts";
import { moduleOf } from "../decode/client.ts";
import type { Aliases, Analyses, AnalysisInfo, Change, DecoderInfo, LinesInfo, Progress, SettingInfo } from "../decode/protocol.ts";
import type { Names } from "../render/names.ts";
import type { Addable } from "./add-list.ts";
import { cutChosen, el, optionOf } from "./dom.ts";
import { covering, lacking } from "./lines.ts";
import { passLine } from "./pass-line.ts";
import { Pictures, type Pictured } from "./pictures.ts";
import { hides, placeEntries, type RowPlace } from "./row-place.ts";
import { settingField, settingFrom, settingText, settingWords } from "./setting-field.ts";
import { putEntries } from "./sheet.ts";
import { whyNone } from "./why-none.ts";
import { tr, trN } from "../tr.ts";

/** What takes a decoder's analysis off. */
export const takesOff = (label: string) => ({ label: tr("Take it off"), title: tr("Take off {name}, and every decoder that reads it", { name: label }) });

export interface DecoderFormHost {
  /** The analyses as bound, the aliases, and each pass's progress, as last told. */
  decoding(): { readonly analyses: Analyses | null; readonly aliases: Aliases | null; readonly progress: readonly Progress[] };
  /** Makes a change: answered once it is made, or refused with why in the analyses' `refused`. */
  change(change: Change): Promise<void>;
  readonly names: Names;
  /** Whether the recording's tables hold analysis `id`. */
  tabled(id: string): boolean;
  pictured(): Pictured | null;
  /** The window, which the small traces are of. */
  window(): readonly [number, number];
  /** Where analysis `k`'s row stands among the others. */
  place(k: number): RowPlace | null;
  /** Takes analysis `k`'s row away. There is always another: the last channel can't be hidden. */
  hide(k: number): void;
  fail(e: unknown): void;
}

export const DECODER_FORM_CSS = `
.decoder-dialog .about { margin: 0; color: var(--ink-2, GrayText); font-size: 12px; line-height: 16px; }
.decoder-dialog .line { overflow-wrap: anywhere; }
@media (hover: hover) { .decoder-dialog .line.cut { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; } }
.decoder-dialog .section { font-weight: 600; }
.decoder-dialog .which { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
.decoder-dialog .either { display: flex; border: 1px solid var(--rule, GrayText); border-radius: 6px; overflow: hidden; }
.decoder-dialog .either button { min-height: 26px; padding: 2px 10px; border: 0; border-radius: 0; }
.decoder-dialog .either button[aria-pressed=true] { background: var(--ink, CanvasText); color: var(--page, Canvas); }
.decoder-dialog .either button[aria-disabled=true] { opacity: .45; cursor: default; }
/* A long name wraps before it takes a dropdown's room. */
.decoder-dialog .naming { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 10px; align-items: center; }
.decoder-dialog .naming > label { font-weight: 600; }
.decoder-dialog .wires { display: grid; grid-template-columns: fit-content(7em) minmax(0, 1fr) 132px; gap: 6px 10px; align-items: center; }
.decoder-dialog .wires > label { font-weight: 600; overflow-wrap: anywhere; }
.decoder-dialog .wires > canvas { width: 132px; height: 24px; background: var(--wash, transparent); }
.decoder-dialog .wires > .past { grid-column: 2 / -1; }
.decoder-dialog .settings { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: start; gap: 10px 12px; }
.decoder-dialog .setting { display: grid; gap: 3px; justify-items: start; min-width: 0; }
.decoder-dialog .setting.all { grid-column: 1 / -1; }
.decoder-dialog .setting > label, .decoder-dialog .default { color: var(--ink-2, GrayText); overflow-wrap: anywhere; }
.decoder-dialog .setting > label.differs { color: var(--ink, CanvasText); font-weight: 600; }
.decoder-dialog .default { font-size: 12px; line-height: 16px; }
.decoder-dialog .rows-of { display: grid; gap: 4px; }
.decoder-dialog .rows-of .typed { display: flex; gap: 6px; align-items: center; }
.decoder-dialog .rows-of .typed > .quiet { white-space: nowrap; }
.decoder-dialog .rows-of button { min-height: 26px; padding: 0 8px; }
@media (pointer: coarse) {
  .decoder-dialog summary { padding-block: 10px; }
  /* The label of a tick is pressed all over its cell. */
  .decoder-dialog .setting:has(> input[type=checkbox]) { position: relative; }
  .decoder-dialog .setting:has(> input[type=checkbox]) > label::after { content: ""; position: absolute; inset: 0; }
}
.decoder-dialog details > :not(summary) { margin-top: 6px; }
.decoder-dialog summary { cursor: pointer; }
.decoder-dialog dl { display: grid; gap: 2px; margin: 0; }
.decoder-dialog dd { margin: 0 0 4px; }
.decoder-dialog .puts { display: flex; }
.decoder-dialog .puts .primary { background: var(--ink, CanvasText); border-color: var(--ink, CanvasText); color: var(--page, Canvas); }
.decoder-dialog .puts .primary[aria-disabled=true] { opacity: .45; cursor: default; }
@media (max-width: 640px) {
  .decoder-dialog .wires { grid-template-columns: fit-content(8em) minmax(0, 1fr) 96px; }
  .decoder-dialog .wires > canvas { width: 96px; height: 28px; }
  .decoder-dialog .either button, .decoder-dialog .puts button { min-height: 40px; }
  .decoder-dialog .rows-of button { min-height: 40px; min-width: 40px; }
}
`;

type Inputs = Analysis["inputs"];

/** What finds a control again once the form is drawn afresh: its key, or an entry's id. */
const keyOf = (e: HTMLElement) => e.dataset.key ?? (e.id || null);
const find = (root: ParentNode, key: string) => [...root.querySelectorAll<HTMLElement>("[data-key], [id]")].find((e) => keyOf(e) === key) ?? null;

/** The analysis a citation names, by its id: the citation's first segment. */
const citedId = (citation: string) => citation.split("/")[0];

/** A port's choices: each channel by the name it shows under, its value its recorded name, with its
 * edges in all where they are known. */
const channelOptions = (a: Analyses, names: Names): HTMLOptionElement[] =>
  a.channels.map((c, k) => {
    const n = a.edges[k] ?? null;
    const counted = (name: string) => (n === null ? name : trN(n, "{name} ({n} edge)", "{name} ({n} edges)", { name, n: n.toLocaleString("en-US") }));
    const { shown, whole } = names.of(c);
    return optionOf({ shown: counted(shown), whole: counted(whole) }, c);
  });

/** A wire or a setting, and what its decoder says of it. */
interface Does {
  readonly name: string;
  readonly about: string | null | undefined;
}

/** Puts what an analysis has decoded in `e`, as the decode says its pass, or why it may decode
 * nothing while it has none. Where its decoder stopped, that line says why too: it stays as high as
 * it was, and the whole of it is its title, so it moves nothing in a form that is open; a finger, which
 * finds no title, has all of it there. */
function showPass(e: HTMLElement, p: Progress | undefined, whyNone: string | null): void {
  const { text, stopped } = passLine(p, whyNone);
  if (stopped !== e.classList.contains("cut")) {
    e.style.minHeight = stopped && e.offsetHeight > 0 ? `${e.offsetHeight}px` : "";
    e.classList.toggle("cut", stopped);
  }
  if (e.textContent !== text) e.textContent = text;
  e.title = stopped ? text : "";
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** What the reader chose and typed that isn't made yet: for each table, channels by port, null for
 * none, and settings by name. */
interface Held {
  readonly inputs: Record<string, string | null>;
  readonly given: Record<string, unknown>;
}

export class DecoderForm {
  readonly el = el("div", "form-of");
  readonly #host: DecoderFormHost;
  /** What it adds, null for the form of a decoder that is there: its id then. */
  readonly #add: Addable | null;
  readonly id: string | null;
  readonly #done: () => void;
  readonly #held: Held[];
  /** How many of a run of lines the form shows, by its table and name: at first as many as take in the
   * channels given, then as many as the reader chooses, so that taking a channel away hides no row. */
  readonly #lines: Record<string, number> = {};
  /** The settings the reader had before they pressed "the recording's". */
  readonly #yours: Map<string, Record<string, unknown>>;
  /** What is typed for its name and not taken yet. */
  #name: string | null = null;
  #refused: string | null = null;
  #refusedKey: string | null = null;
  /** The changes under way: one waits for the one before. */
  #making: Promise<void> = Promise.resolve();
  #more = false;
  #drawn = "";
  #drawing = false;
  /** While a button is held down. */
  #still = false;
  readonly #pictures: Pictures;
  readonly #canvases = new Map<string, HTMLCanvasElement>();

  /** Of `what`: something to add, or the decoder there with that id. `done` puts the sheet away.
   * `yours` is kept from form to form. */
  constructor(host: DecoderFormHost, what: Addable | string, yours: Map<string, Record<string, unknown>>, done: () => void) {
    [this.#host, this.#yours, this.#done] = [host, yours, done];
    [this.#add, this.id] = typeof what === "string" ? [null, what] : [what, null];
    this.#held = (this.#add?.tables ?? [null]).map(() => ({ inputs: {}, given: {} }));
    this.#pictures = new Pictures(() => host.pictured(), (e) => host.fail(e));
    this.draw();
  }

  /** The decoder the form is of, while it is there. */
  get #info(): AnalysisInfo | null {
    return this.#host.decoding().analyses?.analyses.find((a) => a.id === this.id) ?? null;
  }

  /** What the sheet is called. */
  get title(): string {
    return this.#info?.label ?? this.#add!.label;
  }

  get gone(): boolean {
    return this.id !== null && !this.#info;
  }

  /** The tables as bound, or as adding starts them, each with its settings. */
  get #tables(): readonly { readonly table: Analysis; readonly settings: readonly SettingInfo[] }[] {
    const info = this.#info;
    if (!info) return (this.#add?.tables ?? []).map((table, t) => ({ table, settings: this.#add!.settings[t] ?? [] }));
    const { id, decoder, version, label } = info;
    return [{ table: { id, decoder, version, label, inputs: Object.fromEntries(info.inputs), settings: {} }, settings: info.settings }];
  }

  /** Table `t`'s inputs as the form has them. */
  #inputs(t: number, was: Inputs, held = this.#held[t].inputs): Inputs {
    const now: Record<string, string | { readonly analysis: string }> = { ...was };
    for (const [port, c] of Object.entries(held)) {
      if (c === null) delete now[port];
      else now[port] = c;
    }
    return now;
  }

  /** Whatever changed is in it, its focus and what is being typed kept. */
  draw(focus: string | null = null): void {
    const { analyses: a, aliases, progress } = this.#host.decoding();
    if (!a || this.gone || this.#still) return;
    const k = a.analyses.findIndex((x) => x.id === this.id);
    const drawn = JSON.stringify([this.#info ?? this.#add!.id, a.channels, a.edges, aliases?.lines ?? [], this.#held, this.#lines, this.#name, this.#refused, this.#refusedKey, [...this.#host.names.shown], this.#yours.has(this.id ?? ""), k < 0 ? null : this.#host.place(k)]);
    if (drawn !== this.#drawn) {
      this.#drawn = drawn;
      const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
      const key = focus ?? (active && this.el.contains(active) ? keyOf(active) : null);
      const caret = active instanceof HTMLInputElement && active.type === "text" ? ([active.selectionStart, active.selectionEnd] as const) : null;
      this.#drawing = true;
      this.el.replaceChildren(...this.#parts(a, aliases, k));
      this.#drawing = false;
      const again = key === null ? null : (find(this.el, key) ?? find(this.el, `${key} 0`));
      again?.focus({ preventScroll: true });
      if (caret && again instanceof HTMLInputElement && again.type === "text") again.setSelectionRange(...caret);
    }
    for (const e of this.el.querySelectorAll<HTMLElement>("[data-pass]")) showPass(e, progress[k], e.dataset.whyNone ?? null);
    this.follow();
  }

  /** Stays as it is until the press on a button that has just begun is over: the press takes what
   * was typed, and the form drawn with that would leave the button elsewhere, or another there. */
  hold(): void {
    this.#still = true;
    const over = new AbortController();
    const letGo = () => {
      over.abort();
      // After its click.
      setTimeout(() => {
        this.#still = false;
        if (this.el.isConnected) this.draw();
      });
    };
    for (const type of ["pointerup", "pointercancel"]) addEventListener(type, letGo, { capture: true, signal: over.signal });
  }

  /** The small traces, of the window as it stands. */
  follow(): void {
    if (!this.el.isConnected) return;
    for (const [, canvas] of this.#canvases) this.#pictures.draw(canvas, canvas.dataset.channel ?? null, this.#host.window());
  }

  /** The first of its controls that it needs: a name it can do without. */
  get first(): HTMLElement | null {
    return this.el.querySelector<HTMLElement>("[data-key]:not(#form-name)");
  }

  /** What is typed and not taken is let go. */
  letGo(): void {
    this.#name = null;
    for (const h of this.#held) for (const list of [h.inputs, h.given]) for (const key of Object.keys(list)) delete list[key];
  }

  /** The sheet shuts: what was typed is taken still. */
  leave(): void {
    if (this.id !== null) this.#take();
    this.#pictures.clear();
  }

  #parts(a: Analyses, aliases: Aliases | null, k: number): HTMLElement[] {
    const info = this.#info;
    const out: HTMLElement[] = [];
    let ready = true;
    const does: Does[] = [];
    const tables = this.#tables;
    if (tables.length === 1) out.push(this.#naming(a, tables[0].table));
    const from = tables.map(({ table }) => moduleOf(table.decoder)).find((f) => f !== undefined);
    if (from !== undefined) out.push(el("p", "quiet line", tr("from {from}", { from: from })));
    if (info) {
      const why = whyNone(info.inputs, a.channels, a.edges, this.#host.names.shown);
      const decoded = el("p", "quiet line figures");
      decoded.dataset.pass = "";
      if (why !== null) decoded.dataset.whyNone = why;
      out.push(decoded);
      if (this.#host.tabled(info.id) && info.settings.length > 0) out.push(this.#which(info));
    }
    for (const [t, { table, settings }] of tables.entries()) {
      const decoder = a.decoders.find((d) => d.name === table.decoder && d.version === table.version);
      const name = table.label ?? decoder?.label ?? table.decoder;
      if (tables.length > 1) out.push(el("div", "section", name));
      const inputs = this.#inputs(t, table.inputs);
      const reads = Object.values(inputs).find((i) => typeof i !== "string");
      if (reads) {
        const up = tables.find((x) => x.table.id === reads.analysis)?.table.label ?? a.analyses.find((x) => x.id === reads.analysis)?.label ?? reads.analysis;
        out.push(el("p", "quiet reads", tr("reads {read}", { read: up })));
      } else if (decoder?.wire) {
        const wires = el("div", "wires");
        this.#wires(wires, a, t, decoder, name, inputs);
        does.push(...decoder.ports.map((p) => ({ name: p.called, about: p.about })));
        ready &&= this.#ready(t, decoder, inputs);
        out.push(wires);
      }
      if (settings.length > 0) {
        const grid = el("div", "settings");
        grid.append(...settings.map((s) => this.#setting(t, s)));
        does.push(...settings.map((s) => ({ name: s.label ?? s.name, about: s.about })));
        out.push(grid);
      }
    }
    const more = this.#moreOf(info, aliases, does);
    if (more) out.push(more);
    const status = el("div", "status", this.#refused === null ? "" : tr("Not done: {why}", { why: this.#refused }));
    status.setAttribute("aria-live", "polite");
    status.hidden = this.#refused === null;
    out.push(status);
    if (info) {
      const own = el("div", "entries");
      putEntries(own, [[
        ...placeEntries(this.#host.place(k), () => this.draw()),
        { id: "form-hide", icon: "hide", ...hides(() => this.#host.hide(k)) },
        { id: "form-remove", icon: "bin", ...takesOff(info.label), run: () => void this.#remove() },
      ]], () => {});
      out.push(own);
    } else out.push(this.#puts(ready));
    return out;
  }

  /** The two ways the settings stand: the recording's, and the reader's own. */
  #which(info: AnalysisInfo): HTMLElement {
    const differing = info.settings.filter((s) => s.recorded !== null);
    const kept = this.#yours.get(info.id);
    const line = el("div", "which");
    const either = el("div", "either");
    either.setAttribute("role", "group");
    either.setAttribute("aria-label", tr("Settings"));
    const way = (words: string, key: string, on: boolean, off: boolean, press: () => void) => {
      const b = el("button", null, words);
      Object.assign(b, { type: "button", ariaPressed: String(on) });
      b.dataset.key = key;
      if (off) b.setAttribute("aria-disabled", "true");
      b.addEventListener("click", () => !on && !off && press());
      return b;
    };
    either.append(
      way(tr("the recording's"), "form theirs", differing.length === 0, false, () => {
        this.#yours.set(info.id, Object.fromEntries(differing.map((s) => [s.name, settingText(s)])));
        this.#give(Object.fromEntries(differing.map((s) => [s.name, settingFrom(s, s.recorded!)])));
      }),
      way(tr("yours"), "form yours", differing.length > 0, differing.length === 0 && !kept, () => {
        this.#yours.delete(info.id);
        this.#give(kept!);
      }),
    );
    line.append(el("span", null, tr("Settings")), either);
    return line;
  }

  #give(values: Readonly<Record<string, unknown>>): void {
    Object.assign(this.#held[0].given, values);
    this.#take(true);
  }

  /** How many of `run`'s lines the form of table `t` shows. */
  #count(t: number, run: LinesInfo, ports: DecoderInfo["ports"], has: (port: string) => boolean): number {
    return (this.#lines[`${t} ${run.name}`] ??= covering(run, ports, has));
  }

  /** Whether each wire of table `t` has the channel it needs. */
  #ready(t: number, decoder: DecoderInfo, inputs: Inputs): boolean {
    const has = (port: string) => typeof inputs[port] === "string";
    const runs = decoder.lines.map((run) => ({ run, ports: decoder.ports.slice(run.first, run.first + Math.max(...run.counts)) }));
    if (runs.some(({ run, ports }) => lacking(run, ports, this.#count(t, run, ports, has), has) !== null)) return false;
    const past = new Set(runs.flatMap(({ run, ports }) => ports.slice(this.#count(t, run, ports, has)).map((p) => p.name)));
    return decoder.ports.every((p) => p.optional || has(p.name) || past.has(p.name));
  }

  /** Table `t`'s wires, each with its channel and a small trace of it. */
  #wires(into: HTMLElement, a: Analyses, t: number, decoder: DecoderInfo, name: string, inputs: Inputs): void {
    const has = (port: string) => typeof inputs[port] === "string";
    const put = (port: string, c: string | null, key: string) => {
      this.#held[t].inputs[port] = c;
      this.#take();
      this.draw(key);
    };
    for (const [k, p] of decoder.ports.entries()) {
      const run = decoder.lines.find((l) => k >= l.first && k < l.first + Math.max(...l.counts));
      const ports = run ? decoder.ports.slice(run.first, run.first + Math.max(...run.counts)) : [];
      const count = run ? this.#count(t, run, ports, has) : 0;
      if (run && k === run.first && run.counts.length > 1) {
        const select = el("select", null);
        select.dataset.key = `form ${t} lines ${run.name}`;
        const label = el("label", null, run.name);
        select.id = label.htmlFor = `form-${t}-lines-${run.name}`;
        select.append(...run.counts.map((n) => new Option(n === 0 ? tr("none") : String(n), String(n))));
        select.value = String(count);
        select.addEventListener("change", () => {
          const chosen = (this.#lines[`${t} ${run.name}`] = Number(select.value));
          // Those it no longer shows give up their channels.
          for (const x of ports.slice(chosen)) if (has(x.name)) this.#held[t].inputs[x.name] = null;
          this.#take();
          this.draw(select.dataset.key);
        });
        into.append(label, select, el("span", null));
      }
      if (run && k - run.first >= count) continue;
      const chosen = inputs[p.name];
      const select = el("select", null);
      select.dataset.key = `form ${t} port ${p.name}`;
      select.setAttribute("aria-label", `${name}: ${p.called}`);
      const label = el("label", null, p.called);
      label.htmlFor = select.id = `form-${t}-port-${p.name}`;
      if (p.about) label.title = p.about;
      const none = new Option(tr("none"), "");
      none.disabled = !p.optional;
      select.append(none, ...channelOptions(a, this.#host.names));
      select.value = typeof chosen === "string" ? chosen : "";
      // The count of the one chosen would be cut off: it is the field's title.
      if (typeof chosen === "string" && select.selectedIndex > 0) {
        const own = select.options[select.selectedIndex];
        [select.title, own.text] = [(own.title ||= own.text), this.#host.names.of(chosen).shown];
        cutChosen(select);
      }
      select.addEventListener("change", () => put(p.name, select.value || null, select.dataset.key!));
      const at = `${t} ${p.name}`;
      const canvas = this.#canvases.get(at) ?? el("canvas", null);
      canvas.setAttribute("aria-hidden", "true");
      this.#canvases.set(at, canvas);
      if (typeof chosen === "string") canvas.dataset.channel = chosen;
      else delete canvas.dataset.channel;
      into.append(label, select, canvas);
      // Under the last of them, what so many lack.
      const lacks = run && k - run.first === count - 1 ? lacking(run, ports, count, has) : null;
      if (lacks !== null) into.append(el("span", "about lacks past", lacks));
    }
  }

  /** Setting `s` of table `t`: its name, its control, and what it is where nobody says otherwise. */
  #setting(t: number, s: SettingInfo): HTMLElement {
    const [key, id] = [`form ${t} ${s.name}`, `form-${t}-${s.name}`];
    const { given } = this.#held[t];
    const cell = el("div", s.type === "list" ? "setting all" : "setting");
    if (s.about) cell.title = s.about;
    // Its label where its decoder gives one, its key on hover.
    const label = el("label", null, s.label ?? s.name);
    Object.assign(label, { title: s.name, htmlFor: id });
    if ((s.recorded ?? null) !== null || (s.byDefault ?? null) !== null) label.classList.add("differs");
    const field = settingField(s, {
      id, key, value: s.name in given ? given[s.name] : settingText(s), invalid: this.#refusedKey === key,
      keyed: (e, key) => {
        e.dataset.key = key;
        return e;
      },
      hold: (v) => (given[s.name] = v),
      take: () => !this.#drawing && this.#take(),
      less: (rows, key) => {
        given[s.name] = rows;
        this.#take();
        this.draw(key);
      },
    });
    cell.append(label, field, el("span", "default", tr("default {value}", { value: settingWords(s.defaultText ?? s.default) })));
    // Where the analysis as bound differs from the recording's tables, their value.
    if (s.recorded !== null && s.recorded !== undefined) cell.append(el("span", "default recorded", tr("recording's: {value}", { value: String(s.recorded) })));
    return cell;
  }

  /** What `table` is called: the name given for it, over its decoder's own. */
  #naming(a: Analyses, table: Analysis): HTMLElement {
    const own = a.decoders.find((d) => d.name === table.decoder && d.version === table.version)?.label ?? "";
    const cell = el("div", "naming");
    const label = el("label", null, tr("Name"));
    const field = el("input", null);
    Object.assign(field, { type: "text", id: "form-name", spellcheck: false, autocomplete: "off", placeholder: own, value: this.#name ?? this.#called ?? "" });
    label.htmlFor = field.id;
    field.addEventListener("input", () => (this.#name = field.value));
    field.addEventListener("change", () => !this.#drawing && this.#take());
    field.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.isComposing && this.#add) void this.#put();
    });
    cell.append(label, field);
    return cell;
  }

  /** The name the reader or the recording gave the decoder that is there. */
  get #called(): string | null {
    return this.#host.decoding().analyses?.tables.find((t) => t.id === this.id)?.label ?? null;
  }

  /** What the decoder is, where its result comes from, its citations, and what its wires and settings do. */
  #moreOf(info: AnalysisInfo | null, aliases: Aliases | null, does: readonly Does[]): HTMLElement | null {
    const out: HTMLElement[] = [];
    if (info) {
      const on = info.reads === null ? null : (this.#host.decoding().analyses!.analyses[info.reads]?.label ?? tr("an analysis"));
      // The decoder and the record in plain words, the worker's on hover.
      const what = el("p", "quiet line", on === null ? tr("{name} decoder, version {version}", { name: info.decoder, version: info.version }) : tr("{name} decoder, version {version}, reading {input}", { name: info.decoder, version: info.version, input: on }));
      what.title = `${info.decoder} ${info.version}`;
      const record = el("p", "quiet line", info.recordSaid);
      record.title = `${info.recordSaid}\n${info.record}`;
      out.push(what, record);
      const cited = (aliases?.lines ?? []).filter(([c]) => citedId(c) === info.id);
      if (cited.length > 0) out.push(citedLines(cited));
    }
    const said = does.filter((d) => d.about);
    if (said.length > 0) {
      const list = el("dl", "about");
      for (const d of said) list.append(el("dt", "section", d.name), el("dd", null, d.about!));
      out.push(list);
    }
    if (out.length === 0) return null;
    const more = el("details", null);
    more.open = this.#more;
    more.addEventListener("toggle", () => (this.#more = more.open));
    const summary = el("summary", null, tr("More"));
    summary.dataset.key = "form more";
    more.append(summary, ...out);
    return more;
  }

  #puts(ready: boolean): HTMLElement {
    const puts = el("div", "puts");
    const put = el("button", "primary", tr("Put it on"));
    put.type = "button";
    put.dataset.key = "form put";
    put.addEventListener("click", () => void this.#put());
    if (!ready) put.setAttribute("aria-disabled", "true");
    puts.append(put);
    return puts;
  }

  /** Has what the reader chose and typed made, once the changes before are: nothing while a wire
   * still needs its channel. */
  #take(focus = false): void {
    if (this.id === null) return;
    const [{ inputs, given }] = this.#held;
    const asked = { inputs: { ...inputs }, given: { ...given }, name: this.#name };
    this.#making = this.#making.then(() => this.#make(asked, focus)).catch((e) => this.#host.fail(e));
  }

  async #make(asked: Held & { readonly name: string | null }, focus: boolean): Promise<void> {
    if (asked.name !== null && this.#info) {
      if (asked.name !== (this.#called ?? "")) await this.#host.change({ name: { analysis: this.id!, to: asked.name } });
      if (this.#name === asked.name) this.#name = null;
    }
    const info = this.#info;
    const a = this.#host.decoding().analyses;
    if (!info || !a) return;
    const held = this.#held[0];
    const bound = Object.fromEntries(info.inputs);
    const inputs = Object.fromEntries(Object.entries(asked.inputs).filter(([port, c]) => (bound[port] ?? null) !== c));
    const values = Object.fromEntries(Object.entries(asked.given).filter(([name, v]) => !same(v, settingText(info.settings.find((s) => s.name === name)!))));
    // What the reader chose since this was asked for stays held, for the change after it.
    const settle = () => {
      for (const [list, made] of [[held.inputs, asked.inputs], [held.given, asked.given]] as const) {
        for (const key of Object.keys(list)) if (key in made && same(list[key], (made as Record<string, unknown>)[key])) delete list[key];
      }
    };
    if (Object.keys(inputs).length === 0 && Object.keys(values).length === 0) {
      settle();
      [this.#refused, this.#refusedKey] = [null, null];
      return this.draw();
    }
    const decoder = a.decoders.find((d) => d.name === info.decoder && d.version === info.version);
    if (decoder?.wire && !this.#ready(0, decoder, this.#inputs(0, bound, asked.inputs))) return;
    await this.#host.change({ edit: { analysis: info.id, inputs, values } });
    const after = this.#host.decoding().analyses;
    this.#refused = after?.refused ?? null;
    this.#refusedKey = this.#refused !== null && after?.refusedSetting ? `form 0 ${after.refusedSetting.name}` : null;
    if (this.#refused === null) settle();
    if (this.#refused !== null && !this.el.isConnected) return this.#host.fail(new Error(tr("Not done: {why}", { why: this.#refused })));
    this.draw(focus ? null : this.#refusedKey);
  }

  /** Taken off: the sheet shuts as the analyses that lack it come. */
  async #remove(): Promise<void> {
    await this.#host.change({ remove: this.id! });
    const refused = this.#host.decoding().analyses?.refused ?? null;
    if (refused === null) return;
    this.#refused = refused;
    this.draw();
  }

  /** What it adds put on, as one change; refused, the form stays and says why. */
  async #put(): Promise<void> {
    const add = this.#add!;
    if (this.el.querySelector(".puts .primary")?.getAttribute("aria-disabled") === "true") return;
    const tables = add.tables.map((table, t) => ({
      ...table,
      ...(this.#name === null ? {} : { label: this.#name }),
      inputs: this.#inputs(t, table.inputs),
      settings: { ...table.settings, ...this.#held[t].given },
    }));
    await this.#host.change({ add: tables });
    if (!this.el.isConnected) return;
    const after = this.#host.decoding().analyses;
    if (!after?.refused) return this.#done();
    this.#refused = after.refused;
    this.#refusedKey = after.refusedSetting ? `form ${after.refusedSetting.table} ${after.refusedSetting.name}` : null;
    this.draw(this.#refusedKey);
  }
}

/** Each citation of `lines` and where it stands, a line each, whatever it says. */
export function citedLines(lines: readonly (readonly [string, string])[]): HTMLElement {
  const out = el("div", "cited");
  out.append(el("div", "section", tr("Cited")));
  for (const [citation, state] of lines) out.append(el("div", "figures line", citation), el("div", "quiet line", state));
  return out;
}
