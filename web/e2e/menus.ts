// A view's ⋯ menus as a reader uses them: each ⋯ names its place in its part (corner), and so does
// its list; what a right click opens is the place "context". The Open page's menus are the view's,
// in its own document: `page.locator("body")` reaches them, by their places (choose, stage).

import { expect, type Locator, type Page } from "@playwright/test";

/** The ⋯ button of `place` in `view`, and its menu's items. */
export const menuButton = (view: Locator, place: string) => view.locator(`[part~="${place}-menu-button"]`);
export const menuItems = (view: Locator, place: string) => view.locator(`[part~="${place}-menu"] [role=menuitem]`);

/** Opens the ⋯ menu of `place` and takes the item `label` names. */
export async function fromMenu(view: Locator, place: string, label: string | RegExp): Promise<void> {
  await menuButton(view, place).click();
  await view.locator(`[part~="${place}-menu"]`).getByRole("menuitem", { name: label }).click();
}

/** Opens the menu of the item selected, by a right click on its card's heading. */
export const itemMenu = (view: Locator) => view.locator('[part~="details"]:not([part~="kept"]) .heading').click({ button: "right" });

/** Opens it and takes the item `label` names. */
export async function fromItemMenu(view: Locator, label: string | RegExp): Promise<void> {
  await itemMenu(view);
  await view.locator('[part~="context-menu"]').getByRole("menuitem", { name: label }).click();
}

/** On the Open page, the item `label` of the menu of `place` taken. */
export const fromPageMenu = (page: Page, place: string, label: string | RegExp) => fromMenu(page.locator("body"), place, label);

/** What `+ Row` drops down in `view`, dropped down. */
export async function addingRow(view: Locator): Promise<Locator> {
  const sheet = view.locator(".decoder-dialog");
  if (!(await sheet.locator("input.find").isVisible())) await view.locator('[part~="add-row"]').click();
  await expect(sheet.locator("input.find")).toBeFocused();
  return sheet;
}

/** What `+ Row` drops down, its list filtered by `typed` and the option `label` names taken: its form. */
export async function addFrom(view: Locator, typed: string, label: RegExp): Promise<Locator> {
  const d = await addingRow(view);
  await d.locator("input.find").fill(typed);
  await d.locator("[role=option]").filter({ has: view.page().locator(".label", { hasText: label }) }).first().click();
  return d;
}

/** The sheet of the row `name` in a recording that is saved, dropped down from its name. */
export async function rowSheet(view: Locator, name: string): Promise<Locator> {
  await view.locator('[part~="row-name"] button.name').and(view.getByRole("button", { name, exact: true })).click();
  const sheet = view.locator(".channel-dialog");
  await expect(sheet.locator("h2")).toHaveText(name);
  return sheet;
}

/** Takes the row `label` names, one that comes from elsewhere, from what `+ Row` drops down. */
export const fromRow = async (view: Locator, label: string) => (await addingRow(view)).getByRole("button", { name: label, exact: true }).click();

/** On the Open page, the names of a capture's channels in the capture, as their rows stand. */
export const rowOrder = (page: Page) =>
  page.locator(".take-row").evaluateAll((es) => [...es].sort((a, b) => a.getBoundingClientRect().y - b.getBoundingClientRect().y).map((e) => (e as HTMLElement).dataset.source!));

/** On the Open page, the sheet of channel `channel` opened at its row, which holds its exact times.
 * Another's may stand over the row, and is shut first. */
export async function openTimes(page: Page, channel: string): Promise<void> {
  const own = page.locator(`.take-row[data-source="${channel}"] .own`);
  if ((await own.getAttribute("aria-expanded")) === "true") return;
  if (await page.locator("#channel").isVisible()) await page.keyboard.press("Escape");
  await own.click();
}
