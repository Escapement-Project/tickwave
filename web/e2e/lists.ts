// The Open page's list beside the plot, the file's notes. The recording's name has the entry that
// shows it and puts it away.

import { expect, type Page } from "@playwright/test";
import { about } from "./corner.ts";

/** Shows the notes in the file's order. */
export async function notesBeside(page: Page): Promise<void> {
  if (await page.locator("#editor").isVisible()) return;
  await about(page);
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
}
