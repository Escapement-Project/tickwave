// The list A to B in an open view's shelf, or at A alone, as a reader opens it and reads it: a row
// by its channel's name, and what its cells say.

import { expect, type Locator } from "@playwright/test";
import { risen } from "./shelf.ts";

/** A cursor's flag, which stands wherever the view is while the cursor is set. */
export const flag = (view: Locator, which: "a" | "b") => view.locator(`[data-cursor=${which}]`);
export const measure = (view: Locator) => view.locator('[part~="measure"]');
/** What stands beside the list's name: how long A to B is, or where A is. */
export const quiet = (view: Locator) => view.locator('[part~="list"] .quiet');
export const row = (view: Locator, name: string) => measure(view).locator("tr.of").filter({ has: view.page().locator("th span:not(.note)").getByText(name, { exact: true }) });
/** A figure of a row that is pressed to go where it is. */
export const goes = (view: Locator, name: string, figure: "least" | "greatest" | "shortest" | "longest") => row(view, name).locator(`[data-goes=${figure}]`);

/** Opens the list with M, once the shelf has risen into its place. */
export async function openMeasure(view: Locator): Promise<void> {
  if (!(await measure(view).isVisible())) {
    await view.locator(".plot").focus();
    await view.page().keyboard.press("m");
  }
  await expect(measure(view)).toBeVisible();
  await risen(view);
}

/** What each row says, by its channel's name: its cells, and in brackets the line under it. */
export const said = (view: Locator): Promise<Record<string, string>> =>
  measure(view).locator("tr.of").evaluateAll((rows) =>
    Object.fromEntries(rows.map((tr) => {
      const text = (e: Element | null) => (e?.textContent ?? "").replace(/\s+/g, " ");
      const cells = [...tr.querySelectorAll("td:not(.trace)")].map(text).filter((t) => t !== "");
      const note = text(tr.querySelector(".note"));
      return [text(tr.querySelector("th span:not(.note)")), cells.join(" | ") + (note ? ` (${note})` : "")];
    })),
  );
/** What each row says, once every figure is in. */
export async function filled(view: Locator): Promise<Record<string, string>> {
  await expect.poll(async () => Object.values(await said(view)).every((s) => s !== "" && !s.includes("…")), { timeout: 10_000 }).toBe(true);
  return said(view);
}
/** What `name`'s row says, waited for with `expect.poll`. */
export const saidOf = (view: Locator, name: string) => async () => (await said(view))[name];
