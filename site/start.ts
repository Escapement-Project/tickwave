// The page's start: one place to drop or choose a capture or a recording, or to give an address, with
// those opened before and examples under it. The place says why something didn't open, lists the
// recordings of a set, and has the steps for a GitHub attachment. With nothing open it is the page. Else it lies over what is
// open, which stays as it is until something takes its place.

import type { RecordingInfo } from "tickwave";
import { icon } from "../web/src/elements/icons.ts";
import { tr, trParts } from "../web/src/tr.ts";
import { chosen, dropped, inFolder } from "./chosen.ts";
import { linesOf, splitMenu } from "./corner.ts";
import { pickTitle } from "./files.ts";
import { forget, recents } from "./recent.ts";
import { brief, ink, saidOf, sketch } from "./small.ts";

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const root = document.documentElement;

/** Why something didn't open: `of`, as the page names it, and a line for each part of it. */
export interface Refusal {
  readonly of: string;
  readonly say: string;
  readonly lines?: readonly string[];
  readonly cut?: Cut;
  /** Shows the steps to an export from Logic 2. */
  readonly steps?: boolean;
}

/** A recording cut off before its end. */
export interface Cut {
  /** What is left of it, once it has been read: its address on this page, and how far it goes. */
  readonly left: { readonly src: string; readonly to: string } | null;
  repair(): void;
}

/** A recording of a set: its file, its address on this page, and its sidecar's files. */
export interface OneOf {
  readonly file: File;
  readonly src: string;
  readonly sidecar: readonly File[];
}

export interface StartHost {
  take(files: File[], folder: string | null): void;
  address(src: string, annotations: string | null): void;
  /** What is open, as the page names it, and its file where it is from this computer. */
  open(): { readonly name: string; readonly file: File | null } | null;
  /** The reader is back at what is open. */
  back(): void;
}

/** What the place shows, each by its element's id. */
const SHOWS = ["blank", "refused", "pick", "attached"] as const;
type Shows = (typeof SHOWS)[number];

export class Start {
  readonly #host: StartHost;
  readonly #el = byId("start");
  readonly #zone = byId("drop");
  readonly #back = byId("back");
  readonly #running = byId("running");
  #shows: Shows = "blank";
  #set: readonly OneOf[] = [];
  /** What is refused was pressed in the list. */
  #ofSet = false;
  #cut: Cut | null = null;

  constructor(host: StartHost) {
    this.#host = host;
    const folder = byId<HTMLInputElement>("folder");
    splitMenu("choose", tr("More ways to choose"), () => [{ label: tr("Choose a folder"), run: () => folder.click() }]);
    byId("folder-it-wrote").addEventListener("click", () => folder.click());
    byId("repair").addEventListener("click", () => this.#cut?.repair());
    chosen(folder, (files) => host.take(...inFolder(files)));
    for (const id of ["files", "attached-file"]) chosen(byId<HTMLInputElement>(id), (files) => host.take(files, null));
    this.#drops();
    const [src, annotations] = this.#address;
    byId("by-url").addEventListener("submit", (e) => {
      e.preventDefault();
      if (src.value.trim()) host.address(src.value.trim(), annotations.value.trim() || null);
    });
    this.#back.addEventListener("click", () => this.#step());
    this.#el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented || this.#back.hidden) return;
      e.preventDefault();
      this.#step();
    });
    for (const a of byId("examples").querySelectorAll<HTMLElement>(".try")) {
      sketch(a.querySelector<HTMLElement>(".small")!, a.dataset.src!, (info) => info && (a.querySelector(".quiet")!.textContent = brief(info)));
    }
    byId("forget").addEventListener("click", () => {
      forget();
      this.#recents();
      this.#el.focus({ preventScroll: true });
    });
    this.#recents();
  }

  get #address(): [HTMLInputElement, HTMLInputElement] {
    return [byId("src"), byId("annotations")];
  }

  /** Whether the reader sees it. */
  get shown(): boolean {
    return !root.classList.contains("opened") || root.classList.contains("choosing");
  }

  /** The address in its fields. */
  address(src: string, annotations: string): void {
    const [at, beside] = this.#address;
    [at.value, beside.value] = [src, annotations];
    byId<HTMLDetailsElement>("with-sidecar").open = annotations !== "";
  }

  /** To open something, or another, from: with the set that what is open came from, where it did. */
  show(): void {
    const file = this.#host.open()?.file;
    const of = this.#set.some((m) => m.file === file);
    this.#put(of ? "pick" : "blank");
  }

  /** Gives way to what opens. */
  leave(): void {
    root.classList.add("opened");
    root.classList.remove("choosing");
    byId("stage").inert = false;
    byId("told").append(this.#running);
  }

  refuse({ of, say, lines = [], cut, steps = false }: Refusal): void {
    this.#ofSet = this.#shows === "pick" || (this.#shows === "refused" && this.#ofSet);
    byId("refused-name").textContent = of;
    byId("why").textContent = say;
    byId("why-lines").replaceChildren(...linesOf(lines));
    byId("steps").hidden = !steps;
    this.#cut = cut ?? null;
    this.#put("refused", byId("refused"));
    const left = cut?.left;
    byId("left").hidden = byId("left-to").hidden = !left;
    if (!left) return;
    byId("left-to").querySelector("b")!.textContent = left.to;
    const small = Object.assign(document.createElement("i"), { className: "small" });
    byId("left").querySelector(".small")!.replaceWith(small);
    sketch(small, left.src, () => {});
  }

  /** Lists `set`, to open one at a time. */
  several(set: readonly OneOf[]): void {
    this.#set = set;
    byId("pick-title").textContent = pickTitle(set.length);
    byId("pick-list").replaceChildren(...set.map((m) => this.#row(m)));
    this.#put("pick");
  }

  /** The two steps for a GitHub attachment, download and choose, since the page can't read it. The
   * address bar then holds the link that shows them. */
  attached(src: string, name: string): void {
    byId("attached-name").textContent = name;
    byId<HTMLAnchorElement>("attached-link").href = src;
    history.replaceState(null, "", `?${new URLSearchParams({ src })}`);
    const link = Object.assign(document.createElement("a"), { href: location.href, textContent: location.href });
    byId("attached-share").replaceChildren(...trParts("A link that opens these steps: {link}").map((part) => ("name" in part ? link : part.text)));
    this.#put("attached", byId("attached-link"));
  }

  /** Lists the recordings opened by their addresses before, but not the one that is open. */
  #recents(): void {
    const open = this.#host.open() && new URLSearchParams(location.search).get("src");
    const rows = recents(open).map(({ src, annotations, name, picture, ...is }) => {
      const { li, small, facts } = rowOf(name, () => this.#host.address(src, annotations));
      facts.textContent = saidOf(is);
      if (picture) ink(small, picture);
      return li;
    });
    byId("recent").hidden = rows.length === 0;
    byId("recent-list").replaceChildren(...rows);
  }

  #row({ file, src, sidecar }: OneOf): HTMLElement {
    const { li, small, facts } = rowOf(file.name, () => {
      if (this.#host.open()?.file === file) this.back();
      else this.#host.take([file, ...sidecar], null);
    });
    const said = (info: RecordingInfo) => (sidecar.length > 0 ? tr("{facts}, with its annotations", { facts: brief(info) }) : brief(info));
    sketch(small, src, (info, e) => (facts.textContent = info ? said(info) : (e as Error).name === "TickwaveUnfinished" ? tr("Cut off before its end") : tr("It doesn't open")));
    return li;
  }

  /** Shows `what`, over what is open where something is, with the focus on `focus`. */
  #put(what: Shows, focus = this.#el): void {
    this.#shows = what;
    for (const s of SHOWS) byId(s).hidden = s !== what;
    byId("folder-it-wrote").hidden = what !== "refused" || byId("steps").hidden;
    byId("repair").hidden = byId("stays").hidden = what !== "refused" || this.#cut === null;
    const open = this.#host.open();
    root.classList.toggle("opened", open !== null);
    root.classList.toggle("choosing", open !== null);
    byId("stage").inert = open !== null;
    this.#zone.append(this.#running);
    const listed = what === "refused" && this.#ofSet;
    this.#back.hidden = !listed && open === null;
    this.#back.replaceChildren(icon("back"), listed ? tr("Back to the list") : tr("Back to {name}", { name: open?.name ?? "" }));
    [...byId("pick-list").querySelectorAll("button")].forEach((b, i) => b.setAttribute("aria-current", String(this.#set[i].file === open?.file)));
    this.#recents();
    this.#el.scrollTop = 0;
    focus.focus({ preventScroll: true });
  }

  /** To what is open, where the reader chose to keep it. */
  back(): void {
    if (!root.classList.contains("choosing")) return;
    this.leave();
    this.#host.back();
  }

  /** A step back: from a recording of the set that didn't open to the set, else to what is open. */
  #step(): void {
    if (this.#shows === "refused" && this.#ofSet) this.#put("pick");
    else this.back();
  }

  /** What is dropped anywhere on it. */
  #drops(): void {
    const mine = (e: DragEvent) => this.shown && !root.classList.contains("local") && e.dataTransfer?.types.includes("Files");
    document.addEventListener("dragover", (e) => {
      if (!mine(e)) return;
      e.preventDefault();
      this.#zone.classList.add("over");
    });
    document.addEventListener("dragleave", (e) => e.relatedTarget === null && this.#zone.classList.remove("over"));
    document.addEventListener("drop", (e) => {
      this.#zone.classList.remove("over");
      if (!mine(e)) return;
      e.preventDefault();
      void dropped(e.dataTransfer!).then(({ files, folder }) => this.#host.take(files, folder));
    });
  }
}

/** A row of a list of recordings: `name` by its traces, over its facts, and what a press does. */
function rowOf(name: string, press: () => void): { li: HTMLElement; small: HTMLElement; facts: HTMLElement } {
  const row = Object.assign(document.createElement("button"), { type: "button", onclick: press });
  const small = Object.assign(document.createElement("i"), { className: "small" });
  const facts = Object.assign(document.createElement("span"), { className: "quiet", textContent: "\u00a0" });
  row.append(small, Object.assign(document.createElement("b"), { textContent: name }), facts);
  const li = document.createElement("li");
  li.append(row);
  return { li, small, facts };
}
