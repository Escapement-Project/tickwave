// A view's ⋯ menus and filtered lists as a reader uses them: each ⋯ names its place in its part
// (toolbar, selected, list, text, decoders), and so does its list.

import type { Locator } from "@playwright/test";

/** The ⋯ button of `place` in `view`, and its menu's items. */
export const menuButton = (view: Locator, place: string) => view.locator(`[part~="${place}-menu-button"]`);
export const menuItems = (view: Locator, place: string) => view.locator(`[part~="${place}-menu"] [role=menuitem]`);

/** Opens the ⋯ menu of `place` and takes the item `label` names. */
export async function fromMenu(view: Locator, place: string, label: string | RegExp): Promise<void> {
  await menuButton(view, place).click();
  await view.locator(`[part~="${place}-menu"]`).getByRole("menuitem", { name: label }).click();
}

/** The filtered list's button of `place` in `view`, its field, and its options. */
export const pickerButton = (view: Locator, place: string) => view.locator(`[part~="${place}-picker-button"]`);
export const pickerField = (view: Locator, place: string) => view.locator(`[part~="${place}-picker"] input`);
export const pickerOptions = (view: Locator, place: string) => view.locator(`[part~="${place}-picker"] [role=option]`);

/** Opens the filtered list of `place`, types `typed`, and takes the option `label` names. */
export async function pick(view: Locator, place: string, typed: string, label: string | RegExp): Promise<void> {
  if ((await pickerButton(view, place).getAttribute("aria-expanded")) !== "true") await pickerButton(view, place).click();
  await pickerField(view, place).fill(typed);
  await pickerOptions(view, place).filter({ has: view.page().locator(".label", { hasText: label }) }).first().click();
}
