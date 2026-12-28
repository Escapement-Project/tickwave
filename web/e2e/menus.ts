// A view's ⋯ menus and filtered lists as a reader uses them: each ⋯ names its place in its part
// (toolbar), and so does its list; what a right click opens is the place "context". The Open page's
// menus and lists are the view's, in its own document: `page.locator("body")` reaches them, by
// their places (choose, save, stage, add, note, and the note-channels list).

import type { Locator, Page } from "@playwright/test";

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

/** The filtered list's button of `place` in `view`, its field, and its options. */
export const pickerButton = (view: Locator, place: string) => view.locator(`[part~="${place}-picker-button"]`);
export const pickerField = (view: Locator, place: string) => view.locator(`[part~="${place}-picker"] input`);
export const pickerOptions = (view: Locator, place: string) => view.locator(`[part~="${place}-picker"] [role=option]`);

/** On the Open page, the item `label` of the menu of `place` taken. */
export const fromPageMenu = (page: Page, place: string, label: string | RegExp) => fromMenu(page.locator("body"), place, label);

/** On the Open page, channel `channel`'s Time opened, which holds its exact times. */
export async function openTimes(page: Page, channel: string): Promise<void> {
  const b = page.getByRole("button", { name: `Time of ${channel}`, exact: true });
  if ((await b.getAttribute("aria-expanded")) !== "true") await b.click();
}

/** Opens the filtered list of `place`, types `typed`, and takes the option `label` names. */
export async function pick(view: Locator, place: string, typed: string, label: string | RegExp): Promise<void> {
  if ((await pickerButton(view, place).getAttribute("aria-expanded")) !== "true") await pickerButton(view, place).click();
  await pickerField(view, place).fill(typed);
  await pickerOptions(view, place).filter({ has: view.page().locator(".label", { hasText: label }) }).first().click();
}
