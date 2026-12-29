// A view's rows, by the names its names column gives them, for the tests that aim at one or count
// its pixels.

import type { Locator, Page } from "@playwright/test";

/** The middle of the row named `name`, from the plot's top, and of the first row, CSS px. `nth` is
 * for a name that several rows have, as each decoder's bits. */
export function rowMiddle(view: Locator, name: string | null, nth = 0): Promise<number> {
  return view.evaluate(
    (v, [name, nth]) => {
      const rows = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part~="row-name"]')];
      const titled = (row: HTMLElement) => row.querySelector<HTMLElement>(".name:not([hidden])")!.title;
      const row = name === null ? rows[0] : rows.filter((r) => [name, `${name}: `, `${name}, `, `${name}\n`].some((n, i) => (i === 0 ? titled(r) === n : titled(r).startsWith(n))))[nth];
      if (!row) throw new Error(`no row ${name} among ${rows.map(titled).join("; ")}`);
      return parseFloat(row.style.top);
    },
    [name, nth] as const,
  );
}

/** The top of the wire `name`'s row, 28 px high, from the plot's. A key under a name raises it. */
export const wireTop = async (view: Locator, name: string, keyed: boolean) => (await rowMiddle(view, name)) - (keyed ? 7.5 : 14);

/** Opens the decoder `name` on its rows and wires, where it's shut. */
export async function unfold(view: Locator, name: string): Promise<void> {
  const fold = view.getByRole("button", { name: `The rows of ${name}`, exact: true });
  if ((await fold.getAttribute("aria-expanded")) === "false") await fold.click();
}

/** The middle of what the row named `name` draws, from the plot's top: the name stands over it in a
 * plot under 640 px wide. */
export async function traceMiddle(view: Locator, name: string | null, nth = 0): Promise<number> {
  const over = await view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>(".plot")!.clientWidth < 640);
  return (await rowMiddle(view, name, nth)) + (over ? 22 : 0);
}

/** The rows' names, top down, a decoder's with what stands after it: "SPI, SCK CS". */
export function rowNames(view: Locator): Promise<string[]> {
  return view.evaluate((v) =>
    [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part~="row-name"]')]
      .map((r) => [parseFloat(r.style.top), r.querySelector<HTMLElement>(".name:not([hidden])")!.title.replace(/: its (ports and settings|scale and place)[^]*$|\n[^]*$/, "")] as const)
      .sort(([a], [b]) => a - b)
      .map(([, name]) => name),
  );
}

/** What the name of the decoder `name` says on hover of the decode record and of its pass: "" where
 * the record gives all of it. */
export const recordSaid = (view: Locator, name: string) =>
  view.locator(".track-name").filter({ has: view.page().locator(`:not([hidden]):is(button.name[aria-label="${name}"], span.name[title^="${name}"])`) }).locator(".name:not([hidden])").evaluate((b) => (b as HTMLElement).title.split("\n").slice(1).join(" "));

/** What the row named `name` reads, "" where it says nothing. */
export async function readingOf(view: Locator, name: string): Promise<string> {
  const middle = await rowMiddle(view, name);
  return view.evaluate((v, middle) => [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part~="row-name"]')].find((r) => parseFloat(r.style.top) === middle)!.querySelector(".row-reading")!.textContent!, middle);
}

/** Has the page note what the plots draw beside the names of their rows, for `wireKey`. */
export const watchKeys = (page: Page) =>
  page.addInitScript(() => {
    type Drawn = { text: string; x: number; y: number; stroke: string; width: number; dash: number[]; at: number };
    const drawn = new WeakMap<HTMLCanvasElement, Drawn[]>();
    (window as unknown as { drawn: typeof drawn }).drawn = drawn;
    const { clearRect, fillText, stroke, lineTo } = CanvasRenderingContext2D.prototype;
    let line = { stroke: "", width: 0, dash: [] as number[] };
    let end = 0;
    CanvasRenderingContext2D.prototype.clearRect = function (this: CanvasRenderingContext2D, ...a) {
      if (this.canvas instanceof HTMLCanvasElement) drawn.set(this.canvas, []);
      clearRect.apply(this, a);
    };
    CanvasRenderingContext2D.prototype.lineTo = function (this: CanvasRenderingContext2D, x, y) {
      end = x;
      lineTo.call(this, x, y);
    };
    CanvasRenderingContext2D.prototype.stroke = function (this: CanvasRenderingContext2D, ...a: unknown[]) {
      line = { stroke: String(this.strokeStyle), width: this.lineWidth, dash: this.getLineDash() };
      (stroke as (...a: unknown[]) => void).apply(this, a);
    };
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text, x, y, ...rest) {
      drawn.get(this.canvas)?.push({ text, x, y, ...line, at: end });
      fillText.call(this, text, x, y, ...rest);
    };
  });

/** The key drawn by the name of the wire `name`: each part's words, and the line drawn right before
 * them. */
export async function wireKey(view: Locator, name: string): Promise<{ label: string; stroke: string; width: number; dash: number[] }[]> {
  const middle = await rowMiddle(view, name);
  return view.evaluate(
    (v, [name, middle]) => {
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      type Drawn = { text: string; x: number; y: number; stroke: string; width: number; dash: number[]; at: number };
      const all = (window as unknown as { drawn: WeakMap<HTMLCanvasElement, Drawn[]> }).drawn.get(canvas) ?? [];
      const own = all.findIndex((d) => d.text === name && Math.abs(d.y - 4.5 - middle) < 1);
      const key: Drawn[] = [];
      for (const d of all.slice(own + 1)) if (d.at === d.x - 3 && d.y - middle < 24 && d.y > middle) key.push(d); else break;
      return own < 0 ? [] : key.map(({ text, stroke, width, dash }) => ({ label: text, stroke, width, dash }));
    },
    [name, middle] as const,
  );
}
