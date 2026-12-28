// An open view's foot and the shelf over it, as a reader presses and reads them: an entry of the
// foot by its key (find, errors, notes, pairs, persistence, or a decoder's id), the list it opens, and
// what is selected.

import { expect, type Locator } from "@playwright/test";

const OWN = ["find", "errors", "notes", "pairs", "persistence"];

export const entry = (view: Locator, key: string) => view.locator(`[part~="foot-button"][data-key="${OWN.includes(key) ? key : `decoder ${key}`}"]`);
export const shelf = (view: Locator) => view.locator('[part~="shelf"]');
export const list = (view: Locator) => view.locator('[part~="list"]');
/** The card of what is selected, and the one kept beside it. */
export const details = (view: Locator) => view.locator('[part~="details"]:not([part~="kept"])');
export const kept = (view: Locator) => view.locator('[part~="kept"]');

/** The arrow of what is selected to the one before or after it, its place among them, and how many
 * notes the foot counts. */
export const arrow = (view: Locator, which: "Previous" | "Next") => details(view).getByRole("button", { name: which, exact: true });
export const place = (view: Locator) => details(view).locator(".place");
export const noted = (view: Locator) => entry(view, "notes").locator("b");

/** What stands beside the cursors' flags, and a tool there: measure, pairs, trim or clear. */
export const beside = (view: Locator) => view.locator('[part="cursor-tools"]');
export const tool = (view: Locator, key: string) => beside(view).locator(`[data-key="${key}"]`);

/** The rows listed, the control `key` of the list's head, and how many rows it says there are. */
export const rows = (view: Locator) => list(view).locator('[part~="list-rows"] [role=option]');
export const inHead = (view: Locator, key: string) => list(view).locator(`[data-key="${key}"]`);
export const count = (view: Locator) => list(view).locator(".count");
/** What the count says to the eye: a figure keeps the room of its widest, unseen. */
export const says = (view: Locator) => count(view).evaluate((c) => (c as HTMLElement).innerText.replace(/\s+/g, " ").trim());

/** Opens the list of the foot's entry `key`, once the shelf has risen into its place. */
export async function openList(view: Locator, key: string): Promise<void> {
  const b = entry(view, key);
  if ((await b.getAttribute("aria-expanded")) !== "true") await b.click();
  await expect(list(view)).toBeVisible();
  await risen(view);
}

export const risen = (view: Locator) => shelf(view).evaluate((s) => Promise.all(s.getAnimations().map((a) => a.finished)).then(() => {}));

/** Presses `what`, and lets go once the words of `grows` are others. */
export async function pressAsItGrows(what: Locator, grows: Locator): Promise<void> {
  const { mouse } = what.page();
  await what.hover({ position: { x: 14, y: 8 } });
  await mouse.down();
  const was = await grows.textContent();
  await expect(grows).not.toHaveText(was!);
  await mouse.up();
}

/** Types `text` in the find. */
export async function find(view: Locator, text: string): Promise<void> {
  await openList(view, "find");
  await view.locator('[part~="list-find"]').fill(text);
}

/** How many of the rows on screen have a channel's trace drawn beside them, past the wash under
 * their item's own time. */
export const traces = (view: Locator) => rows(view).locator("canvas").evaluateAll((all) => (all as HTMLCanvasElement[]).filter((c) => {
  const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
  return new Set(new Uint32Array(data.buffer)).size > 2;
}).length);
