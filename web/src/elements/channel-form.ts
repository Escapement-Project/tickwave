// What a channel's name drops down in a recording that is saved: the whole of the channel drawn
// small, what it is in, its scale, and its row's place among the others.

import type { Name } from "../render/names.ts";
import type { Channel, ChannelLevels } from "../source.ts";
import { formatCount, formatValue } from "../readouts.ts";
import { levelAlone, levelsAbout } from "../two-levels.ts";
import { el } from "./dom.ts";
import { Pictures, type Pictured } from "./pictures.ts";
import { hides, placeEntries, type RowPlace } from "./row-place.ts";
import type { Shares } from "./sharing.ts";
import { Sheet, putEntries } from "./sheet.ts";
import { tr, trIn, trN } from "../tr.ts";

/** A row of the plot, which an overlay's channels share. */
export interface ChannelRow {
  readonly name: Name;
  readonly channels: readonly Channel[];
  /** Whether its scale is less than the whole of it; null where the reader can't set it. */
  readonly zoomed: boolean | null;
  /** Fits its scale to what the window shows, or puts it back. */
  fit(on: boolean): void;
  /** Its row of how long each pulse lasts; null for one that can have none. */
  readonly lengths: { readonly on: boolean; show(on: boolean): void } | null;
  readonly place: RowPlace | null;
  /** What makes it taller or shorter, null at its end; null for one whose edge the pointer drags. */
  readonly size: { readonly taller: (() => void) | null; readonly shorter: (() => void) | null } | null;
  /** What it can share a row with, and what can be taken out of its. */
  readonly shares: readonly Shares[];
  /** What opens the form of two levels: on each analog channel of it, and on a digital one made so, as it
   * was made. */
  readonly levels: readonly { readonly label: string; readonly whole?: string; run(): void }[];
  /** What lays every rise of it over the others; null for a row of values. */
  readonly lay: { readonly label: string; readonly whole?: string; run(): void } | null;
  /** Null for the last row. */
  readonly hide: (() => void) | null;
  /** Null for a channel that is recorded. */
  readonly remove: (() => void) | null;
}

export interface ChannelFormHost {
  /** The row that `channel`, by its place in the recording, is drawn in, as it is now. */
  row(channel: number): ChannelRow | null;
  /** What a channel is called, whole. */
  wholeName(channel: Pick<Channel, "name">): string;
  /** What a channel shows under. */
  shownName(channel: Pick<Channel, "name">): string;
  /** How many edges the digital `channel` has in all; null where its recording can't say. */
  edges(channel: Channel): Promise<number | null>;
  pictured(): Pictured | null;
  whole(): readonly [number, number];
  fail(e: unknown): void;
}

/** What takes out a channel worked out from others. */
export const takeOut = () => ({ label: tr("Take it out"), title: tr("It's worked out from other channels, which stay as they are") });

export const fitWords = (zoomed: boolean): string => (zoomed ? tr("Back to the whole scale") : tr("Fit its values to the window"));

export const lengthsWords = (on: boolean): string => (on ? tr("Take away the row of how long each pulse lasts") : tr("A row of how long each pulse lasts"));

export const CHANNEL_FORM_CSS = `
.channel-dialog { width: 300px; }
@media (max-width: 640px) { .channel-dialog { width: auto; } }
.channel-dialog .whole { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 2px 10px; align-items: center; }
.channel-dialog .whole > canvas { width: 100%; height: 44px; }
.channel-dialog .whole > .quiet { grid-column: 1 / -1; overflow-wrap: anywhere; }
/* As wide as its figures from the start: the picture keeps its width as they come. */
.channel-dialog .reach { display: grid; align-content: space-between; height: 44px; min-width: 6.5em; text-align: right; font-size: 12px; line-height: 16px; }
.channel-dialog .reach > :only-child { align-self: center; }
`;

export class ChannelForm {
  readonly el = el("div", "pop channel-dialog");
  readonly #host: ChannelFormHost;
  readonly #sheet: Sheet;
  readonly #title = el("h2", null);
  readonly #wholes = el("div", "body");
  readonly #entries = el("div", "entries");
  readonly #pictures: Pictures;
  #opener: () => HTMLElement = () => this.el;
  #channel = -1;

  constructor(host: ChannelFormHost) {
    this.#host = host;
    this.#pictures = new Pictures(() => host.pictured(), (e) => host.fail(e));
    const said = { role: "dialog", part: "channel-dialog", tabindex: "-1" };
    for (const [name, value] of Object.entries(said)) this.el.setAttribute(name, value);
    this.el.hidden = true;
    const top = el("div", "top");
    top.append(this.#title);
    this.el.append(top, this.#wholes, this.#entries);
    this.#sheet = new Sheet(this.el, () => this.#opener(), () => this.#opener(), "right-start", () => this.#fill(), {
      onShut: () => {
        this.#pictures.clear();
        this.#wholes.replaceChildren();
        this.#channel = -1;
      },
    });
  }

  get open(): boolean {
    return this.#sheet.open;
  }

  /** Opened at the row of `channel`; shut, where it is open there. */
  toggle(channel: number, opener: () => HTMLElement): void {
    if (this.open && this.#channel === channel) return this.#sheet.shut(true);
    this.#sheet.shut(false);
    [this.#opener, this.#channel] = [opener, channel];
    this.#sheet.show();
    // Its pictures need their places.
    this.#draw();
  }

  shut(): void {
    this.#sheet.shut(false);
  }

  /** The rows are laid out again. */
  refresh(): void {
    if (!this.open) return;
    if (!this.#host.row(this.#channel)) return this.shut();
    this.#putEntries();
    this.#sheet.follow();
  }

  #fill(): void {
    const row = this.#host.row(this.#channel);
    if (!row) return;
    this.#title.textContent = row.name.shown;
    this.el.setAttribute("aria-label", tr("{name}: its scale and place", { name: row.name.whole }));
    this.#wholes.replaceChildren(...row.channels.map((c) => this.#whole(c, row)));
    this.#putEntries();
  }

  #putEntries(): void {
    const row = this.#host.row(this.#channel)!;
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement?.id;
    const again = () => this.refresh();
    putEntries(this.#entries, [
      row.zoomed === null ? [] : [{ id: "row-fit", icon: "scale", label: fitWords(row.zoomed), run: () => {
        row.fit(!row.zoomed);
        again();
      } }],
      row.size === null ? [] : (["taller", "shorter"] as const).map((way) => ({ id: `row-${way}`, icon: way, label: way === "taller" ? tr("Taller") : tr("Shorter"), disabled: row.size![way] === null, run: () => {
        row.size![way]!();
        again();
      } })),
      row.shares.map(({ icon, label, whole, run }, i) => ({ id: `row-share-${i}`, icon, label, whole, run: () => {
        this.#sheet.shut(true);
        run();
      } })),
      row.lengths === null ? [] : [{ id: "row-lengths", icon: "lengths", label: lengthsWords(row.lengths.on), run: () => {
        row.lengths!.show(!row.lengths!.on);
        again();
      } }],
      row.levels.map(({ label, whole, run }, i) => ({ id: `row-levels-${i}`, icon: "levels", label, whole, run: () => {
        this.#sheet.shut(true);
        run();
      } })),
      row.lay === null ? [] : [{ id: "row-lay", icon: "fold", label: row.lay.label.replace("\n", " "), whole: row.lay.whole?.replace("\n", " "), run: () => {
        this.#sheet.shut(true);
        row.lay!.run();
      } }],
      [
        ...placeEntries(row.place, again),
        { id: "row-hide", icon: "hide", ...hides(row.hide && (() => {
          this.#sheet.shut(true);
          row.hide!();
        })) },
        ...(row.remove ? [{ id: "row-out", icon: "bin", ...takeOut(), run: () => {
          this.#sheet.shut(true);
          row.remove!();
        } } as const] : []),
      ],
    ], () => {});
    if (active) this.#entries.querySelector<HTMLElement>(`#${active}`)?.focus({ preventScroll: true });
  }

  /** What a digital channel with `levels` is made from. */
  #made({ of, high, low }: ChannelLevels): string {
    const from = this.#host.pictured()?.info.channels.find((c) => c.name === of);
    const unit = from?.kind === "analog" ? from.unit : "";
    return levelsAbout(this.#host.shownName({ name: of }), levelAlone(Number(high), unit), levelAlone(Number(low), unit));
  }

  /** The whole of channel `c`, and how far it goes or how many edges it has. */
  #whole(c: Channel, row: ChannelRow): HTMLElement {
    const box = el("div", "whole");
    const canvas = el("canvas", null);
    canvas.dataset.channel = c.name;
    canvas.setAttribute("aria-hidden", "true");
    const reach = el("div", "reach figures");
    const whole = this.#host.wholeName(c);
    const said = [...(row.channels.length > 1 || whole !== row.name.shown ? [whole] : []), ...(whole === c.name ? [] : [tr("recorded as {name}", { name: c.name })])].join(", ");
    if (said) box.append(el("p", "quiet", said));
    if (c.kind === "digital" && c.levels) box.append(el("p", "quiet", this.#made(c.levels)));
    box.append(canvas, reach);
    if (c.kind === "digital") {
      void this.#host.edges(c).then((n) => {
        if (n !== null) reach.replaceChildren(el("span", null, n === 0 ? trIn("a channel with no edges", "still") : trN(n, "{n} edge", "{n} edges", { n: formatCount(n) })));
      }, (e) => this.#host.fail(e));
    }
    return box;
  }

  #draw(): void {
    const channels = new Map(this.#host.row(this.#channel)?.channels.map((c) => [c.name, c]));
    for (const canvas of this.#wholes.querySelectorAll("canvas")) {
      const c = channels.get(canvas.dataset.channel!)!;
      this.#pictures.draw(canvas, c.name, this.#host.whole(), () => {
        const r = c.kind === "analog" ? this.#pictures.reach(canvas) : null;
        if (!r || c.kind !== "analog") return;
        const [least, greatest] = [r.lo, r.hi].map((v) => formatValue(v, c.resolution, c.unit, c.significant));
        const reach = canvas.nextElementSibling!;
        reach.replaceChildren(el("span", null, greatest), el("span", null, least));
      });
    }
  }
}
