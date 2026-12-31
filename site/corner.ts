// The Open page's part of the view's corner: the recording's name, which drops down what the
// recording is and what can be done with it, Save while something isn't saved, and Send. The view
// has the place for them (web/src/elements/corner.ts); while no recording shows they wait in the
// page, out of sight.

import type { RecordingInfo, TickwaveView } from "tickwave";
import { zoomKey } from "../web/src/elements/base.ts";
import { deepActiveElement } from "../web/src/elements/dom.ts";
import type { CapturePictures } from "../web/src/elements/capture-pictures.ts";
import { CORNER, type CornerOwn, type CornerView, type RowsStand, type Sight, type ViewStands } from "../web/src/elements/corner.ts";
import { ICON_CSS, icon } from "../web/src/elements/icons.ts";
import { keepBy } from "../web/src/elements/keep-by.ts";
import { MENU_CSS, Menu, type MenuItem } from "../web/src/elements/menu.ts";
import type { PageRows } from "../web/src/elements/row-setup.ts";
import { formatInterval } from "../web/src/readouts.ts";
import { axisOf, keptIn } from "./carry.ts";
import { DecodedToo, type Bundle } from "./decoded.ts";
import { briefFacts, recordingFacts } from "./facts.ts";
import { PageSettings } from "./settings.ts";
import { SHEET_CSS, Sheet, closeButton, putEntries, type Entry } from "../web/src/elements/sheet.ts";
import { SHOWING, type Shows } from "../web/src/elements/showing.ts";

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** The most lines a list of problems shows. */
const LISTED = 100;
/** How long a button says what it did, ms. */
const DONE_MS = 2000;

/** `items` as a list, with how many more there are past `LISTED`; nothing for none. */
export function linesOf(items: readonly string[]): HTMLElement[] {
  if (items.length === 0) return [];
  const ul = document.createElement("ul");
  for (const item of items.slice(0, LISTED)) ul.append(Object.assign(document.createElement("li"), { textContent: item }));
  const more = items.length - LISTED;
  return more > 0 ? [ul, Object.assign(document.createElement("p"), { textContent: `And ${more} more.` })] : [ul];
}

/** Says what went wrong in `box`: a lead sentence, and a list under it. */
export function problems(box: HTMLElement): { say: (lead: string, items?: readonly string[]) => void; clear: () => void } {
  const clear = () => {
    box.hidden = true;
    box.replaceChildren();
  };
  return {
    clear,
    say(lead, items = []) {
      box.replaceChildren(closeButton(clear));
      box.append(Object.assign(document.createElement("p"), { textContent: lead }), ...linesOf(items));
      box.hidden = false;
    },
  };
}

const listOf = (rows: readonly (readonly [string, string])[]) =>
  rows.flatMap(([k, v]) => [Object.assign(document.createElement("dt"), { textContent: k }), Object.assign(document.createElement("dd"), { textContent: v, className: k === "Content id" ? "id" : "" })]);

/** What a file or a link takes along, as Send says it. */
export interface Sent {
  /** Its notes, or decoders, in words: "Its 4 notes go along". */
  readonly says: string;
  /** Whether what the reader wrote is in it. */
  readonly whole: boolean;
}

export interface CornerHost {
  /** The file as Send names it. */
  file(): string;
  /** The link to the window as it stands, or why there is none. */
  link(): (Sent & { readonly href: string }) | { readonly none: string };
  /** What goes with the file where it has no notes. */
  goes(): Sent;
  send(): Promise<void>;
  /** The recording with its sidecar as they stand, as Save and Send bundle it; null where that can't
   * be read, which the page has said. */
  whole(): Promise<Bundle | null>;
  /** What the page can do with the recording, before what the view can. */
  entries(): readonly (Entry | null)[];
  readonly rows: PageRows;
  /** What stands behind Save's ▾. */
  saving(): readonly MenuItem[];
  /** How the page has the recording, after its own details. */
  details(): readonly (readonly [string, string])[];
  /** Another name was typed for the recording to make. */
  named(): void;
  /** The reader is about to change which rows there are, or where. */
  arranges(): void;
  /** What can be taken back, and made again. */
  readonly undo: Undoes;
}

/** A field that has an undo of its own, for what is typed there. */
const TYPED = "textarea, input:not([type=checkbox], [type=radio], [type=range], [type=button], [type=file])";

/** Undo, in words for its entries: null where there is nothing. */
export interface Undoes {
  readonly back: string | null;
  readonly forth: string | null;
  turn(forth: boolean): void;
}

const DECODED = "It then opens with its decoding done";

export class RecordingCorner {
  readonly #host: CornerHost;
  readonly #holder = byId("corner");
  readonly #own = { name: byId("corner-name"), send: byId("corner-send"), noted: () => this.#noted(), progressed: () => this.#settings.follow(), arranges: () => this.#host.arranges() };
  readonly #name = byId("name");
  readonly #as = byId<HTMLInputElement>("save-as");
  readonly #save = byId<HTMLButtonElement>("save");
  readonly #state = byId("edit-state");
  readonly #more: Menu;
  readonly #sheets: Sheet[];
  readonly #sending: Sheet;
  readonly #settings: PageSettings;
  readonly about: Sheet;
  /** Whether what Save and Send write has the notes of agents too, as the reader ticks it. */
  agentsToo = true;
  /** Whether it has what was decoded. */
  readonly decoded: DecodedToo;
  #info: RecordingInfo | null = null;
  #file = "";
  /** What the recording to make is called while no other name is typed. */
  #stem = "";
  #view: CornerView | null = null;
  #shown: TickwaveView | null = null;
  #stop: (() => void) | null = null;
  /** When a program last read what the page shows. */
  #read: string | null = null;

  constructor(host: CornerHost) {
    this.#host = host;
    // The page's marks, menus and sheets, as the view's are.
    document.head.append(Object.assign(document.createElement("style"), { textContent: ICON_CSS + MENU_CSS + SHEET_CSS }));
    this.#more = splitMenu("stage", "More ways to save, and to discard", () => host.saving());
    this.#name.append(icon("down"));
    const { name, send } = this.#own;
    const [sender, eye] = [byId("send"), byId("read-mark")];
    sender.append(icon("send"));
    const told = byId("told");
    this.about = new Sheet(byId("about"), this.#name, name, "right-start", () => this.#fill(), { keeps: (path) => path.includes(told) });
    const sending = (this.#sending = new Sheet(byId("sending"), sender, send, "bottom-start", () => this.#fillSend()));
    const read = new Sheet(byId("read-by"), eye, name, "right-start", () => {});
    this.#settings = new PageSettings(byId("settings"), name, () => this.#name);
    this.#sheets = [this.about, sending, read, this.#settings.sheet];
    document.addEventListener("keydown", (e) => {
      if (e.key !== "," || !(e.ctrlKey || e.metaKey) || e.altKey || !this.#view || deepActiveElement()?.closest("dialog[open]")) return;
      e.preventDefault();
      this.#openSettings();
    });
    document.addEventListener("keydown", (e) => {
      const at = deepActiveElement();
      if (e.key.toLowerCase() !== "z" || !(e.ctrlKey || e.metaKey) || e.altKey || !this.#view || at?.closest("dialog[open]") || at?.matches(TYPED)) return;
      e.preventDefault();
      host.undo.turn(e.shiftKey);
    });
    addEventListener("beforeprint", () => this.#toPaper());
    this.#name.addEventListener("click", () => this.about.toggle());
    this.#as.addEventListener("input", () => host.named());
    this.#as.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.isComposing) this.#save.click();
    });
    sender.addEventListener("click", () => sending.toggle());
    // One that is dimmed keeps the focus, and does nothing.
    for (const el of [name, send]) el.addEventListener("click", (e) => (e.target as Element).closest('[aria-disabled="true"]') && e.stopPropagation(), true);
    eye.addEventListener("click", () => read.toggle());
    says(byId("copy-link"), "link", "Copy the link");
    says(byId("send-file"), "file", "Download the file");
    byId("agents-too").addEventListener("change", () => {
      this.agentsToo = byId<HTMLInputElement>("agents-too").checked;
      this.#fillSend();
    });
    this.decoded = new DecodedToo({
      now: () => host.whole(),
      changed: () => {
        this.#more.update();
        this.follow();
      },
    });
    byId("decoded-too").addEventListener("change", () => this.decoded.tick());
    byId("copy-link").addEventListener("click", () => void this.#copy());
    byId("send-file").addEventListener("click", async () => {
      sending.shut(true);
      await host.send();
    });
  }

  /** Takes its place in `view`, over the recording `info` in the file `file`. */
  enter(view: TickwaveView, info: RecordingInfo, file: string): void {
    this.leave();
    [this.#info, this.#file, this.#shown, this.agentsToo] = [info, file, view, true];
    this.decoded.enter(info.decodeRecorded ?? null);
    this.#view = (view as unknown as { [CORNER](own: CornerOwn | null): CornerView })[CORNER]({ ...this.#own, rows: this.#host.rows });
    this.#settings.enter(this.#view);
    // What the page has to say of the recording stands by its name.
    this.#stop = keepBy(this.#own.name, byId("told"), "right-start");
    this.title(file);
    this.state("");
  }

  /** Whether it has something dropped down. */
  get open(): boolean {
    return this.#sheets.some((s) => s.open);
  }

  /** Back into the page, before its view goes. */
  leave(): void {
    for (const s of this.#sheets) s.shut(false);
    this.#settings.leave();
    this.#more.close(false);
    this.#stop?.();
    this.#stop = this.#view = null;
    this.#holder.append(this.#own.name, this.#own.send);
  }

  /** The recording's name, short of its extension, whole on hover. */
  title(name: string): void {
    byId("shown-name").textContent = name.replace(/\.tickwave$/i, "");
    byId("about-name").textContent = name;
    this.#name.title = `${name}: what it is, and what to do with it`;
  }

  /** What is open, as it is named here. */
  get called(): string {
    return this.#as.hidden ? byId("shown-name").textContent! : this.named;
  }

  focus(): void {
    this.#name.focus({ preventScroll: true });
  }

  /** What the recording to make is called, without .tickwave: as typed, else `stem`. */
  get named(): string {
    return this.#as.value.trim().replace(/\.tickwave$/i, "").replace(/[/\\]/g, "_") || this.#stem;
  }

  /** The recording to make goes by `stem` while the reader types no other name; `fresh` lets go of
   * one typed for another. */
  call(stem: string, fresh: boolean): void {
    if (fresh || this.named === this.#stem) this.#as.value = stem;
    this.#stem = stem;
  }

  /** How many notes the view has, in words. */
  get notes(): string {
    return this.#view?.notes() ?? "0";
  }

  /** Whether agents wrote some of them, so that they can be left out. */
  get #byAgents(): boolean {
    const a = this.#view?.agents();
    return a !== undefined && (a.count > 0 || a.more);
  }

  /** The tick for agents' notes in Save's menu; null where there are none. */
  get agents(): MenuItem | null {
    return this.#byAgents ? { label: "Save agents' notes too", ticked: this.agentsToo, run: () => (this.agentsToo = !this.agentsToo) } : null;
  }

  /** Whether it has decoders, so that what they find can be kept. */
  get #decodes(): boolean {
    return this.#shown?.recipe != null;
  }

  /** The tick for what was decoded in Save's menu, with what it adds; null where nothing is. */
  get decodes(): MenuItem | null {
    const { on, says } = this.decoded;
    return this.#decodes ? { label: "Save what was decoded too", title: says.startsWith("It can't") ? says : DECODED, ticked: on, says, run: () => this.decoded.tick() } : null;
  }

  /** What Send's file takes along of its notes; null where there are none. */
  #along(): Sent | null {
    const n = this.notes;
    if (n === "0") return null;
    const all = n === "1" ? "Its note" : `Its ${n} notes`;
    const { count, more } = this.#view!.agents();
    if (this.agentsToo || !this.#byAgents) return { says: `${all} ${n === "1" ? "goes" : "go"} along`, whole: true };
    if (more || n.endsWith("+")) return { says: "Its notes go along, without agents'", whole: true };
    const left = Number(n.replaceAll(",", "")) - count;
    if (left === 0) return { says: n === "1" ? "Its note doesn't go along" : "None of its notes go along", whole: false };
    return { says: `${left.toLocaleString("en-US")} of its ${n} notes ${left === 1 ? "goes" : "go"} along`, whole: true };
  }

  /** How the recording is to open as the view stands, in place of how its sidecar has it, and what
   * Save says of that; null where it opens so already, or that isn't read yet. */
  get opens(): ReturnType<typeof keptIn> {
    const [info, at] = [this.#info, this.#view?.opens()];
    if (!info || !at) return null;
    const axis = axisOf(info);
    return keptIn(at.stored, { shown: at.shown, hidden: this.hiddenDecoders, window: at.window, from: axis }, axis, info.channels.map((c) => c.name));
  }

  /** The decoders `ids` have no row from now on, and every other one has. */
  hideDecoders(ids: readonly string[]): void {
    this.#view?.hideDecoders(ids);
  }

  /** The decoders without a row, by their ids. */
  get hiddenDecoders(): readonly string[] {
    return this.#view?.hiddenDecoders() ?? [];
  }

  /** The view as the reader has it, for one that takes its place to `stand` so. */
  get stands(): ViewStands | null {
    return this.#view?.stands() ?? null;
  }

  stand(to: ViewStands): void {
    this.#view?.stand(to);
  }

  /** Opens the form for a digital channel on `name`: an analog one, or a digital one made so. */
  digital(name: string): void {
    this.#view?.digital(name);
  }

  /** The rows, and the view's other calls for Undo, as `CornerView` has them. */
  get arranged(): RowsStand | null {
    return this.#view?.arranged() ?? null;
  }

  arrange(to: RowsStand): void {
    this.#view?.arrange(to);
  }

  async landed(): Promise<void> {
    await this.#view?.landed();
  }

  see(what: Sight): void {
    this.#view?.see(what);
  }

  took(said: Parameters<CornerView["took"]>[0]): void {
    this.#view?.took(said);
  }

  decoderName(decoder: string, version: number): string {
    return this.#view?.decoderName(decoder, version) ?? decoder;
  }

  get pictures(): CapturePictures | null {
    return this.#view?.pictures ?? null;
  }

  get info(): RecordingInfo | null {
    return this.#info;
  }

  async included(name: string, hand: string): Promise<File[]> {
    return (await this.#view?.included(name, hand)) ?? [];
  }

  /** Whether there is something to save, which `title` says more of, and whether the recording is
   * still to be made: it can't be sent then. */
  unsaved(is: boolean, title: string, making: boolean): void {
    const save = this.#save;
    const had = save.matches(":focus") || this.#more.button.matches(":focus");
    if (!is || making) this.#more.close(false);
    save.hidden = !is;
    this.#more.button.hidden = !is || making;
    this.#name.classList.toggle("unsaved", is && !making);
    this.#name.classList.toggle("making", making);
    this.#as.hidden = !making;
    byId("send").hidden = making;
    save.title = title;
    if (is) this.state("");
    // The focus was on what has gone.
    else if (had) this.#name.focus({ preventScroll: true });
  }

  /** Whether the name to save as can be typed: not while Save is at work. */
  set inert(is: boolean) {
    this.#as.inert = is;
  }

  /** Whether another recording is on its way: saving or sending this one would end that. */
  set awaits(is: boolean) {
    if (is) {
      this.#more.close(false);
      this.#sending.shut(false);
    }
    for (const b of [this.#save, this.#more.button, byId("send")]) {
      if (is) b.setAttribute("aria-disabled", "true");
      else b.removeAttribute("aria-disabled");
    }
  }

  /** What became of the last save, in Save's place, `whole` on hover. */
  state(says: string, whole = says): void {
    this.#state.textContent = says;
    this.#state.title = whole;
  }

  /** A program has read what the page shows. */
  read(): void {
    this.#read = new Date().toTimeString().slice(0, 8);
    const said = `A program on this computer has read what this page shows. Last at ${this.#read}, by tickwave viewing.`;
    const mark = byId("read-mark");
    mark.classList.add("on");
    mark.ariaLabel = mark.title = said;
    byId("read-said").textContent = said;
    if (this.about.open) this.#fillDetails();
  }

  /** What can be undone is another. */
  undoes(): void {
    if (this.about.open) this.#noted();
  }

  /** What the name or Send dropped down before the notes were read says them too: under the name never
   * under a press, which would lose its entry. */
  #noted(): void {
    if (this.#sending.open) this.#fillSend();
    if (!this.about.open) return;
    if (document.documentElement.matches(":active")) return void setTimeout(() => this.#noted(), 100);
    const entry = () => [...byId("entries").querySelectorAll("button")];
    const on = entry().find((b) => b === document.activeElement)?.textContent;
    this.#fill();
    entry().find((b) => b.textContent === on)?.focus({ preventScroll: true });
  }

  /** The recording's facts, and what can be done with it, as they stand. */
  #fill(): void {
    const [info, view] = [this.#info, this.#view];
    if (!info || !view) return;
    byId("brief").replaceChildren(...listOf(briefFacts(info, view.notes())));
    const line = view.decoded();
    byId("record-line").textContent = line?.said ?? "";
    byId("record-line").hidden = !line;
    this.#fillDetails();
    const e = view.entries(() => this.#name);
    const phone = matchMedia("(max-width: 640px)").matches;
    const own = (item: MenuItem | null | undefined, mark: Entry["icon"]): Entry | null => (item ? { ...item, icon: mark } : null);
    putEntries(byId("entries"), [
      this.#host.entries(),
      [own(e?.note, "addnote")],
      [this.#turns(false, phone), this.#turns(true, phone), own(e?.reset, "reset"), own(e?.settings, "sliders")],
      [own(e?.picture, "wave"), own(e?.export, "copy"), ...(phone ? [] : [{ label: "Print", icon: "text", run: () => print() } as const, own(e?.keys, "keyboard")])],
      [{ label: "Settings…", icon: "setup", ...(phone ? {} : { keys: `${zoomKey()} ,` }), run: () => this.#settings.sheet.show() }],
    ], () => this.about.shut(true));
  }

  /** What Undo takes back, or with `forth` Redo makes again. */
  #turns(forth: boolean, phone: boolean): Entry {
    const { undo } = this.#host;
    const [name, says] = forth ? ["Redo", undo.forth] : ["Undo", undo.back];
    return {
      label: says === null ? name : `${name}: ${says}`,
      icon: forth ? "redo" : "undo",
      disabled: says === null,
      ...(!phone && { keys: `${zoomKey()} ${forth ? "⇧ " : ""}Z` }),
      run: () => undo.turn(forth),
    };
  }

  #fillDetails(): void {
    const read: [string, string][] = document.documentElement.classList.contains("local")
      ? [["Read by programs", this.#read === null ? "Not since the page opened" : `Last at ${this.#read}, by tickwave viewing`]]
      : [];
    byId("facts").replaceChildren(...listOf([...recordingFacts(this.#info!, this.#file), ...this.#host.details(), ...read]));
  }

  #fillSend(): void {
    const link = this.#host.link();
    const goes = this.#along() ?? this.#host.goes();
    byId("agents-go").hidden = !this.#byAgents;
    byId<HTMLInputElement>("agents-too").checked = this.agentsToo;
    byId("decoded-go").hidden = !this.#decodes;
    byId<HTMLInputElement>("decoded-too").checked = this.decoded.on;
    byId("decoded-says").hidden = !this.#decodes;
    byId("decoded-says").textContent = this.decoded.says;
    const none = "none" in link;
    byId("by-link").classList.toggle("none", none);
    byId("by-link").classList.toggle("left", !none && !link.whole);
    byId("link-says").textContent = none ? link.none : link.says;
    const share = byId<HTMLAnchorElement>("share");
    share.hidden = byId("copy-link").hidden = none;
    if (!none) share.textContent = share.title = share.href = link.href;
    says(byId("copy-link"), "link", "Copy the link");
    byId("file-name").textContent = this.#host.file();
    byId("file-says").textContent = goes.says;
    byId("sending").classList.toggle("along", goes.whole);
    const page = this.#view?.entries(() => byId("send"))?.page;
    putEntries(byId("send-more"), page ? [[{ ...page, icon: "copy" }]] : [], () => this.#sending.shut(true));
  }

  /** The window moved, or what isn't saved changed. */
  follow(): void {
    if (this.#sending.open) this.#fillSend();
    this.#settings.follow();
  }

  /** What a print says over the plot: the recording's name, and which stretch of it that is. */
  #toPaper(): void {
    const [info, showing] = [this.#info, (this.#shown as (TickwaveView & Shows) | null)?.[SHOWING]?.()];
    byId("paper-name").textContent = byId("shown-name").textContent;
    // For a persistence view, the part of the recording it looks at.
    const stretch = showing?.persistence ? showing.persistence.part : showing?.window;
    if (!info || !stretch) return void (byId("paper-stretch").textContent = "");
    const [start, end] = stretch;
    const time = (tick: number, of = end - start) => formatInterval(tick, info.timebase, { num: Math.max(1, Math.round(of / 1000)), den: 1 });
    const all = time(info.length, info.length);
    byId("paper-stretch").textContent = start <= 0 && end >= info.length ? `All of it, ${all}` : `${time(start)} to ${time(end)}, of ${all}`;
  }

  /** The settings, or away with them, and the focus back where it was. */
  #openSettings(): void {
    const { sheet } = this.#settings;
    // What else has dropped down goes first, as it gives the focus back.
    for (const s of this.#sheets) if (s !== sheet) s.shut(true);
    sheet.toggle();
  }

  async #copy(): Promise<void> {
    const [b, share] = [byId("copy-link"), byId<HTMLAnchorElement>("share")];
    try {
      await navigator.clipboard.writeText(share.href);
    } catch {
      // Not allowed, or no secure page: the address is there to copy by hand.
      getSelection()?.selectAllChildren(share);
      return;
    }
    says(b, "ready", "Copied");
    setTimeout(() => says(b, "link", "Copy the link"), DONE_MS);
  }
}

/** Button `b` with a mark and its words. */
function says(b: HTMLElement, mark: Entry["icon"], words: string): void {
  b.replaceChildren(icon(mark), words);
}

/** A split control's ▾, by its place: a menu named `name` of `items`. */
export function splitMenu(place: string, name: string, items: () => readonly MenuItem[]): Menu {
  const m = new Menu(place, name, items, () => null);
  m.button.textContent = "▾";
  m.button.classList.add("button");
  byId(`${place}-more`).replaceChildren(m.button, m.list);
  return m;
}
