// The Open page's lists beside the plot, a capture's channels and the file's notes, of which it
// shows one at a time. The recording's name has the entries that show and put them away.

import { expect, type Page } from "@playwright/test";
import { about } from "./corner.ts";

async function beside(page: Page, button: string, list: string): Promise<void> {
  if (await page.locator(list).isVisible()) return;
  await about(page);
  await page.locator(button).click();
  await expect(page.locator(list)).toBeVisible();
}

/** Shows the capture's channels. */
export const channelsBeside = (page: Page) => beside(page, "#show-channels", "#settings");

/** Shows the notes in the file's order. */
export const notesBeside = (page: Page) => beside(page, "#edit", "#editor");
