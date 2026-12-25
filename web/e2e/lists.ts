// The Open page's lists beside the plot, a capture's channels and the notes' editor, of which it
// shows one at a time.

import { expect, type Page } from "@playwright/test";

/** Shows the capture's channels. */
export async function channelsBeside(page: Page): Promise<void> {
  const button = page.locator("#show-channels");
  if ((await button.getAttribute("aria-expanded")) !== "true") await button.click();
  await expect(page.locator("#settings")).toBeVisible();
}

/** Shows the notes' editor. */
export async function notesBeside(page: Page): Promise<void> {
  const button = page.locator("#edit");
  if ((await button.getAttribute("aria-expanded")) !== "true") await button.click();
  await expect(page.locator("#editor")).toBeVisible();
}
