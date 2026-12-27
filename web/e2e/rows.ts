// A view's rows, by the names its names column gives them, for the tests that aim at one or count
// its pixels.

import type { Locator } from "@playwright/test";

/** The middle of the row named `name`, from the plot's top, and of the first row, CSS px. `nth` is
 * for a name that several rows have, as each decoder's bits. */
export function rowMiddle(view: Locator, name: string | null, nth = 0): Promise<number> {
  return view.evaluate(
    (v, [name, nth]) => {
      const rows = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part~="row-name"]')];
      const titled = (row: HTMLElement) => row.querySelector<HTMLElement>(".name:not([hidden])")!.title;
      const row = name === null ? rows[0] : rows.filter((r) => [name, `${name}: `, `${name}, `].some((n, i) => (i === 0 ? titled(r) === n : titled(r).startsWith(n))))[nth];
      if (!row) throw new Error(`no row ${name} among ${rows.map(titled).join("; ")}`);
      return parseFloat(row.style.top);
    },
    [name, nth] as const,
  );
}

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
      .map((r) => [parseFloat(r.style.top), r.querySelector<HTMLElement>(".name:not([hidden])")!.title.replace(/: its ports and settings$/, "")] as const)
      .sort(([a], [b]) => a - b)
      .map(([, name]) => name),
  );
}

/** What the row named `name` reads, "" where it says nothing. */
export async function readingOf(view: Locator, name: string): Promise<string> {
  const middle = await rowMiddle(view, name);
  return view.evaluate((v, middle) => [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part~="row-name"]')].find((r) => parseFloat(r.style.top) === middle)!.querySelector(".row-reading")!.textContent!, middle);
}
