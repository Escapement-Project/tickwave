// How the reader has the Open page work, kept in this browser beside its face, and the sheet that says
// so: each choice a picture of what it does, taken up by the view as it is pressed.

import type { CornerView, Decoded, Ways } from "../web/src/elements/corner.ts";
import { zoomKey } from "../web/src/elements/base.ts";
import { Sheet } from "../web/src/elements/sheet.ts";
import { tr } from "../web/src/tr.ts";

const KEY = "tickwave-settings";
/** What a decoder's list may hold, MB. A page's WebAssembly has 4 GB at most and gives none back, so the
 * next step would fit in none. */
const MEMORY = [40, 75, 150, 300, 600, 1200, 2400] as const;
/** About as many as the decoders' worker holds in a megabyte. */
const ITEMS_A_MB = 1000;
/** In how many columns the memory is drawn. */
const COLUMNS = 122;
/** How tall that is, px. */
const TALL = 44;

interface Settings {
  readonly wheel: Ways["wheel"];
  readonly values: Ways["values"];
  readonly fit: boolean;
  /** What a decoder's list may hold, MB. */
  readonly memory: (typeof MEMORY)[number];
}

const AS_IT_COMES: Settings = { wheel: "zoom", values: "hex", fit: false, memory: 150 };
const MAY_BE: { readonly [K in keyof Settings]: readonly Settings[K][] } = {
  wheel: ["zoom", "scroll"],
  values: ["hex", "decimal", "binary"],
  fit: [false, true],
  memory: MEMORY,
};

/** What is kept, with what another version of the page may have put there. */
function kept(): Record<string, unknown> {
  try {
    return { ...(JSON.parse(localStorage.getItem(KEY) ?? "{}") as object) };
  } catch {
    return {};
  }
}

function read(): Settings {
  const all = kept();
  const one = <K extends keyof Settings>(k: K): Settings[K] => MAY_BE[k].find((v) => v === all[k]) ?? AS_IT_COMES[k];
  return { wheel: one("wheel"), values: one("values"), fit: one("fit"), memory: one("memory") };
}

/** Keeps `k`, unless it is as it comes, and leaves the others as another tab may have them by now. */
function keep<K extends keyof Settings>(k: K, value: Settings[K]): void {
  const all = kept();
  if (value === AS_IT_COMES[k]) delete all[k];
  else all[k] = value;
  try {
    if (Object.keys(all).length > 0) localStorage.setItem(KEY, JSON.stringify(all));
    else localStorage.removeItem(KEY);
  } catch { /* the browser keeps nothing for this page */ }
}

const grouped = (n: number) => n.toLocaleString("en-US");
const itemsOf = (s: Settings) => s.memory * ITEMS_A_MB;

/** What stays decoded, in words; `most` for the longest they get as the memory changes. */
function says(s: Settings, d: Decoded | null, most: boolean): string {
  if (!d) return tr("A decoder's list holds {n} items at most. The rest is decoded again when you go there", { n: grouped(itemsOf(s)) });
  const of = { all: grouped(d.all), name: d.name };
  if (d.rows >= d.all && !most) return tr("All {all} items of {name} stay decoded", of);
  return tr("{n} of the {all} items of {name} stay decoded around the window. The rest is decoded again when you go there", { n: grouped(most ? d.all : d.rows), ...of });
}

/** The columns of `d` that `on` holds of, as the outline of a bar each. */
function bars(d: Decoded | null, on: (at: number) => boolean): string {
  const most = Math.max(1, ...(d?.columns ?? []));
  return Array.from({ length: COLUMNS }, (_, n) => {
    if (!on(((n + 0.5) / COLUMNS) * (d?.length ?? 0))) return "";
    const count = d?.columns[n] ?? 0;
    // By the root, so that a few beside many still show.
    const tall = count === 0 ? 1.5 : Math.max(3, Math.sqrt(count / most) * (TALL - 10));
    return `M${n} ${TALL - 3}h.6v${-tall}h-.6z`;
  }).join("");
}

export class PageSettings {
  readonly sheet: Sheet;
  #is = read();
  #view: CornerView | null = null;
  readonly #el: HTMLElement;
  readonly #memory: HTMLInputElement;
  /** What was last said to stay decoded. */
  #stays: Decoded | null = null;
  /** Whether what stays decoded is being asked, and whether to ask once more after that. */
  #asking = false;
  #again = false;

  /** `el` as the page has it, standing by `at` and giving the focus to `home` where nothing had it. */
  constructor(el: HTMLElement, at: HTMLElement, home: () => HTMLElement) {
    this.#el = el;
    this.#memory = this.#of("input[type=range]");
    this.#memory.max = String(MEMORY.length - 1);
    this.#of(".zoom-key").textContent = zoomKey();
    this.sheet = new Sheet(el, null, at, "right-start", () => this.#fill(), {
      // The wheel's choices aren't there on a phone.
      first: () => [...el.querySelectorAll<HTMLElement>("input:checked")].find((i) => i.offsetParent !== null) ?? null,
      home,
    });
    el.addEventListener("input", (e) => {
      const i = e.target as HTMLInputElement;
      if (i === this.#memory) this.#set("memory", MEMORY[i.valueAsNumber]!);
      else if (i.name === "wheel") this.#set("wheel", i.value as Settings["wheel"]);
      else if (i.name === "values") this.#set("values", i.value as Settings["values"]);
      else this.#set("fit", i.value === "window");
    });
  }

  #of<E extends Element = HTMLElement>(what: string): E {
    return this.#el.querySelector<E>(what)!;
  }

  /** Has `view` work so, from before it reads anything. */
  enter(view: CornerView): void {
    this.#view = view;
    this.#work();
  }

  leave(): void {
    this.#view = this.#stays = null;
    this.#asking = false;
  }

  #work(): void {
    const { wheel, values, fit } = this.#is;
    this.#view?.works({ wheel, values, fit, listAtMost: itemsOf(this.#is) });
  }

  #set<K extends keyof Settings>(k: K, value: Settings[K]): void {
    this.#is = { ...this.#is, [k]: value };
    keep(k, value);
    this.#work();
    this.#fill();
  }

  #fill(): void {
    const { wheel, values, fit, memory } = this.#is;
    for (const [name, value] of [["wheel", wheel], ["values", values], ["fit", fit ? "window" : "whole"]]) {
      this.#of<HTMLInputElement>(`input[name=${name}][value=${value}]`).checked = true;
    }
    for (const p of this.#el.querySelectorAll<HTMLElement>("[data-wheel]")) p.classList.toggle("off", p.dataset.wheel !== wheel);
    const size = memory >= 1000 ? `${(memory / 1000).toFixed(1)} GB` : `${memory} MB`;
    this.#memory.value = String(MEMORY.indexOf(memory));
    this.#memory.ariaValueText = this.#of(".size").textContent = size;
    this.#draw();
    this.#ask();
  }

  /** What stays decoded may be otherwise: the window moved, or more is decoded. */
  follow(): void {
    if (this.sheet.open) this.#ask();
  }

  #ask(): void {
    this.#again = true;
    if (!this.#asking) void this.#answered();
  }

  /** Asks and draws until nothing has changed meanwhile, one ask at a time. */
  async #answered(): Promise<void> {
    const view = this.#view;
    this.#asking = true;
    while (this.#again) {
      this.#again = false;
      const stays = (await view?.stays(COLUMNS).catch(() => null)) ?? null;
      if (this.#view !== view) return;
      this.#stays = stays;
      this.#draw();
    }
    this.#asking = false;
  }

  #draw(): void {
    const d = this.#stays;
    const [from, to] = d?.at ?? [0, 0];
    const held = (at: number) => from <= at && at < to;
    this.#of(".held-bars").setAttribute("d", bars(d, held));
    this.#of(".other-bars").setAttribute("d", bars(d, (at) => !held(at)));
    const frame = this.#of(".keeps i");
    frame.hidden = !d;
    if (d) {
      frame.style.setProperty("--middle", `${((from + to) / 2 / d.length) * 100}%`);
      frame.style.setProperty("--wide", `${((to - from) / d.length) * 100}%`);
    }
    this.#of(".said").textContent = says(this.#is, d, false);
    this.#of(".longest").textContent = says(this.#is, d, true);
  }
}
