// The sheet at `+ Row` for a channel worked out from others: a current from the voltage over a shunt,
// a power, or a difference. What it comes to is drawn over the whole of a capture or a recording before
// it is added, from a small recording of only the channels it takes. For a digital one it asks only which
// channel: the view's own form has the rest.

import type { Derive, FromWorker, Settings, ToWorker } from "../web/src/convert/protocol.ts";
import type { CapturePictures } from "../web/src/elements/capture-pictures.ts";
import { cutChosen, optionOf, titleChosen } from "../web/src/elements/dom.ts";
import { Sheet } from "../web/src/elements/sheet.ts";
import { Names } from "../web/src/render/names.ts";
import type { RecordingInfo } from "../web/src/source.ts";
import type { StartedWorker } from "../web/src/wasm/start.ts";
import { converter } from "./converter.ts";
import { inputsOf, operands, product, renamed, type Choice, type Make } from "./derive.ts";
import type { Row, Taking } from "./taking.ts";

export interface WorkedOutHost {
  /** The analog channels there are to work `make` out from. */
  choices(make: Make): readonly Choice[];
  /** The names no other channel can have. */
  names(): readonly string[];
  /** Null while there is no view. */
  pictures(): CapturePictures | null;
  /** What makes the small recording for a picture of `d`; null where there is nothing to make it from. */
  trial(d: Derive): Promise<ToWorker | null> | ToWorker | null;
  /** Adds `d`, or answers why it can't be. */
  add(d: Derive): Promise<string | null>;
  /** Has the reader set the levels of a digital channel on the channel `from`. */
  digital(from: string): void;
}

/** A name for each while the reader types none. */
const NAMES: Record<Exclude<Make, "digital">, string> = { current: "I", power: "P", difference: "Difference" };
/** What a sensor's channel is likely called. */
const SENSOR = /sens|shunt/i;
/** How long the figures stay as they are before they are tried, ms. */
const TRY_MS = 250;

/** Why there is no channel to try or add yet, and the field that says so. */
interface Missing {
  readonly why: string;
  readonly at: HTMLElement;
}

/** The channels to work from in a capture's table. */
export const captureChoices = (taking: Taking, make: Make): Choice[] =>
  taking.rows
    .filter((r) => (make === "digital" ? r.analog : r.typedUnit || r.derive?.rule === "sensor"))
    .map((r) => ({ key: r.key, name: taking.called(r.key), unit: r.typedUnit?.value.trim() ?? r.unit ?? "", added: r.derive !== null }));

/** The channels to work from in a finished recording. One that states no unit can't be given one there,
 * which only a digital one does without. */
export function recordingChoices(info: RecordingInfo, make: Make): Choice[] {
  const names = new Names(info);
  return info.channels.flatMap((c) =>
    c.kind === "analog" && (make === "digital" || (c.unit !== "" && (!c.derived || c.derived.op === "scale"))) ? [{ key: c.name, name: names.of(c.name), unit: c.unit, added: c.derived !== undefined }] : [],
  );
}

/** `of`, a capture's settings, for only `d` and the channels it takes, made quickly rather than small. */
export function alone(d: Derive, taking: Taking, of: Settings): Settings {
  const rowOf = (key: string): Row => taking.row(key)!;
  const takes = operands(d).map(rowOf);
  const sensors = takes.flatMap((r) => r.derive ?? []);
  const stored = [...new Set([...takes, ...sensors.flatMap((s) => operands(s).map(rowOf))])].filter((r) => !r.derive);
  return {
    ...of,
    channels: stored.map((r) => [r.key, taking.nameOf(r.key)]),
    units: taking.units(stored, (r) => taking.nameOf(r.key)),
    derived: [...sensors, d].map((e) => renamed(e, e === d ? d.name : taking.nameOf(e.name), taking.nameOf)),
    level: 1,
  };
}

export class WorkedOut {
  readonly #host: WorkedOutHost;
  readonly #box: HTMLElement;
  readonly #sheet: Sheet;
  readonly #inputs: readonly { row: HTMLElement; word: HTMLElement; select: HTMLSelectElement; canvas: HTMLCanvasElement }[];
  #opener: HTMLElement;
  #make: Make = "current";
  /** The sensor goes by what its output stands for, not by a shunt and its amplifier. */
  #byOutput = false;
  #named = false;
  #trial: StartedWorker | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** What the picture is of, or is about to be. */
  #tried = "";

  constructor(box: HTMLElement, host: WorkedOutHost) {
    [this.#box, this.#host, this.#opener] = [box, host, box];
    this.#inputs = [...box.querySelectorAll<HTMLElement>(".in")].map((row) => ({ row, word: row.querySelector("label")!, select: row.querySelector("select")!, canvas: row.querySelector("canvas")! }));
    this.#sheet = new Sheet(box, () => this.#opener, () => this.#opener, "right-start", () => {}, {
      onShut: () => {
        this.#stop();
        this.#tried = "";
        host.pictures()?.clear();
      },
    });
    for (const b of box.querySelectorAll<HTMLElement>("[data-make]")) b.addEventListener("click", () => this.#pick(b.dataset.make as Make));
    this.#get("first").addEventListener("click", () => this.#to("current"));
    this.#get("by").addEventListener("click", () => {
      this.#byOutput = !this.#byOutput;
      this.#draw();
      this.#box.querySelector<HTMLElement>(`[data-by="${this.#byOutput ? "output" : "shunt"}"] input`)?.focus();
    });
    box.addEventListener("input", (e) => {
      if (e.target === this.#get("name")) this.#named = this.#field("name").value.trim() !== "";
      this.#draw();
    });
    this.#get("add").addEventListener("click", () => void this.#submit());
    box.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" || e.isComposing || !(e.target instanceof HTMLInputElement)) return;
      e.preventDefault();
      void this.#submit();
    });
  }

  get open(): boolean {
    return this.#sheet.open;
  }

  show(opener: HTMLElement): void {
    this.#opener = opener;
    if (this.#host.choices(this.#make).length === 0) this.#make = "digital";
    this.#sheet.show();
    // Its pictures need their places.
    this.#draw();
  }

  shut(): void {
    this.#sheet.shut(true);
  }

  #get = <T extends HTMLElement = HTMLElement>(name: string): T => this.#box.querySelector<T>(`[data-field="${name}"]`)!;
  #field = (name: string): HTMLInputElement => this.#get<HTMLInputElement>(name);

  /** The reader chose `make`: a digital one goes straight to its levels where one channel can have them. */
  #pick(make: Make): void {
    const all = this.#host.choices(make);
    if (make === "digital" && all.length === 1) this.#levels(all[0].key);
    else this.#to(make);
  }

  /** Goes on to the form in the view, which has the focus from then on. */
  #levels(from: string): void {
    this.#sheet.shut(false);
    this.#host.digital(from);
  }

  #to(make: Make): void {
    if (make !== this.#make) for (const { select } of this.#inputs) select.replaceChildren();
    this.#make = make;
    this.#draw();
  }

  /** The fields that the kind chosen takes, their channels drawn, and what they come to. */
  #draw(): void {
    const [box, make] = [this.#box, this.#make];
    for (const b of box.querySelectorAll<HTMLElement>("[data-make]")) b.setAttribute("aria-pressed", String(b.dataset.make === make));
    this.#get("circuit").hidden = make !== "current";
    this.#get("out").hidden = this.#get("called").hidden = make === "digital";
    this.#get("add").textContent = make === "digital" ? "Set its levels" : "Add the row";
    for (const e of box.querySelectorAll<HTMLElement>("[data-by]")) e.classList.toggle("off", (e.dataset.by === "output") !== this.#byOutput);
    this.#get("by").textContent = this.#byOutput ? "By a shunt and its gain" : "By what its output stands for";
    const wants = inputsOf(make, this.#host.choices(make));
    const taken: string[] = [];
    for (const [i, { row, word, select, canvas }] of this.#inputs.entries()) {
      const want = wants[i];
      row.hidden = want === undefined;
      if (!want) continue;
      word.textContent = want.word;
      const had = select.value;
      select.replaceChildren(...want.of.map((c) => optionOf(c.name, c.key)));
      const free = want.of.filter((c) => !taken.includes(c.key));
      const likely = free.find((c) => SENSOR.test(c.name.shown) === (want.word === "Sensor"));
      const at = free.find((c) => c.key === had) ?? likely ?? free[0] ?? want.of[0];
      if (at) select.value = at.key;
      titleChosen(select, "");
      cutChosen(select);
      taken.push(select.value);
      const none = want.word === "Current" && want.of.length === 0;
      select.hidden = canvas.hidden = none;
      if (i === 1) this.#get("first").hidden = !none;
      // One worked out here is drawn from the capture as any other is.
      if (at) this.#host.pictures()?.draw(canvas, at.key);
    }
    if (make === "digital") return this.#stop();
    if (!this.#named) this.#field("name").value = this.#freeName(NAMES[make]);
    this.#ask();
  }

  /** `own`, or with a number after it where a channel has that. */
  #freeName(own: string): string {
    const taken = new Set(this.#host.names());
    for (let n = 1; ; n++) {
      const name = n === 1 ? own : `${own} ${n}`;
      if (!taken.has(name)) return name;
    }
  }

  /** The channel the fields ask for, but for a digital one. */
  #asked(): Derive | Missing {
    const from = this.#inputs.filter((i) => !i.row.hidden);
    const empty = from.find((i) => i.select.value === "");
    if (empty) return { why: `There's no channel for ${empty.word.textContent}.`, at: empty.select.hidden ? this.#get("first") : empty.select };
    const name = this.#field("name").value.trim();
    if (this.#make === "power" || this.#make === "difference") return { name, rule: this.#make, from: [from[0].select.value, from[1].select.value] };
    const sensor = { name, rule: "sensor", from: from[0].select.value } as const;
    const text = (field: string) => this.#field(field).value.trim();
    if (this.#byOutput) {
      const lacks = ["output", "reading"].find((f) => text(f) === "");
      if (lacks) return { why: "Say what its output stands for, such as 100 mV for 1 mA.", at: this.#field(lacks) };
      return { ...sensor, output: text("output"), reading: text("reading"), zero: text("at-zero") || null };
    }
    const gain = text("gain") || "1";
    const lacks = (["shunt", "gain"] as const).find((f) => product(f === "gain" ? gain : text(f), "1") === null);
    if (lacks) return { why: lacks === "shunt" ? "Give the shunt's resistance, in Ω." : "The gain is a number over 0.", at: this.#field(lacks) };
    // A volt for each amp is a millivolt for each milliamp.
    return { ...sensor, output: `${product(text("shunt"), gain)} mV`, reading: "1 mA", zero: text("zero") ? `${text("zero").replace(",", ".")} mV` : null };
  }

  /** Has what the fields ask for drawn, once they stay as they are; nothing where they don't say. */
  #ask(): void {
    const d = this.#asked();
    const what = "why" in d ? "" : JSON.stringify({ ...d, name: "" });
    this.#say(null);
    if (what !== "" && what === this.#tried) return;
    this.#stop();
    this.#tried = what;
    this.#get("out").classList.toggle("stale", what !== "");
    if ("why" in d) this.#blank();
    else this.#timer = setTimeout(() => void this.#try(d), TRY_MS);
  }

  async #try(d: Derive): Promise<void> {
    const what = this.#tried;
    const message = await this.#host.trial(d);
    // Asked for something else since, or shut.
    if (!message || what !== this.#tried) return;
    const refused = (why: string) => {
      this.#stop();
      // The next one is tried whatever changed, the name too.
      this.#tried = "";
      this.#blank();
      this.#say(why);
    };
    this.#trial = converter("tickwave trial", message, (m: FromWorker) => {
      if (m.op === "failed") refused(m.message);
      if (m.op !== "converted" && m.op !== "worked-out") return;
      this.#stop();
      const reach = this.#get("reach");
      void this.#host.pictures()?.tried(this.#get<HTMLCanvasElement>("result"), new File([m.file], "trial.tickwave"), d.name, (...figures) => {
        this.#get("out").classList.remove("stale");
        reach.replaceChildren(...figures.map((f) => Object.assign(document.createElement("span"), { textContent: f })));
      });
    }, refused);
  }

  #stop(): void {
    clearTimeout(this.#timer);
    this.#trial?.terminate();
    this.#trial = null;
  }

  #blank(): void {
    this.#get<HTMLCanvasElement>("result").width = 0;
    this.#get("reach").replaceChildren();
    this.#get("out").classList.remove("stale");
  }

  #say(why: string | null): void {
    const problem = this.#get("problem");
    problem.textContent = why ?? "";
    problem.hidden = why === null;
  }

  async #submit(): Promise<void> {
    if (this.#make === "digital") return this.#levels(this.#inputs[0].select.value);
    const d = this.#asked();
    if ("why" in d) {
      this.#say(d.why);
      d.at.focus();
      return;
    }
    this.#stop();
    const add = this.#get<HTMLButtonElement>("add");
    add.disabled = true;
    const why = await this.#host.add(d);
    add.disabled = false;
    this.#say(why);
    if (why !== null) return;
    this.#named = false;
    for (const f of this.#box.querySelectorAll("input")) f.value = "";
    this.shut();
  }
}
