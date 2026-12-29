// The Open page's corner as a reader uses it: the recording's name with what it drops down, Save
// beside it, and Send.

import { expect, type Locator, type Page } from "@playwright/test";
import { fromPageMenu } from "./menus.ts";

/** What the name drops down, dropped down. */
export async function about(page: Page): Promise<Locator> {
  const sheet = page.locator("#about");
  if (!(await sheet.isVisible())) await page.locator("#name").click();
  await expect(sheet).toBeVisible();
  return sheet;
}

/** The entry `label` of what the name drops down, which `about` shows. */
export const entry = (page: Page, label: string | RegExp) => page.locator("#entries button").filter({ has: page.locator("span:not(.more)", { hasText: label }) });

/** Takes the entry `label`. */
export async function fromName(page: Page, label: string | RegExp): Promise<void> {
  await about(page);
  await entry(page, label).click();
}

/** The fields for how the recording is stored, in what the name drops down, its encoding opened. */
export async function storing(page: Page): Promise<Locator> {
  const form = (await about(page)).locator("#storing");
  if ((await form.locator("details").getAttribute("open")) === null) await form.locator("summary").click();
  return form;
}

/** The start, over what is open, to open another. */
export async function another(page: Page): Promise<void> {
  await fromName(page, "Open another…");
  await expect(page.locator("#start")).toBeVisible();
}

/** Why something didn't open, as the start says it. */
export const refused = (page: Page): Locator => page.locator("#why");

/** Every fact the name's sheet has, each by what it is called, and the sheet put away again. */
export async function facts(page: Page): Promise<Record<string, string>> {
  const sheet = await about(page);
  if ((await sheet.locator("details.all").getAttribute("open")) === null) await sheet.locator("details.all summary").click();
  const said = await page.locator("#facts").evaluate((dl) => Object.fromEntries([...dl.querySelectorAll("dt")].map((dt) => [dt.textContent!, dt.nextElementSibling!.textContent!])));
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  return said;
}

/** Waits for the facts to say `what` of `of`. */
export async function factsSay(page: Page, of: string, what: string | RegExp): Promise<void> {
  const matching = typeof what === "string" ? expect.stringContaining(what) : expect.stringMatching(what);
  await expect.poll(() => facts(page)).toMatchObject({ [of]: matching });
}

/** What Send drops down, dropped down. */
export async function sending(page: Page): Promise<Locator> {
  const sheet = page.locator("#sending");
  if (!(await sheet.isVisible())) await page.locator("#send").click();
  await expect(sheet).toBeVisible();
  return sheet;
}

/** The link Send gives for the window as it stands. */
export async function linkOf(page: Page): Promise<string> {
  const sheet = await sending(page);
  const href = await page.locator("#share").getAttribute("href");
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  return href!;
}

/** Sends the file. */
export async function sendFile(page: Page): Promise<void> {
  await sending(page);
  await page.locator("#send-file").click();
}

/** Has the page save the notes and decoders as a file of their own: with Save for a recording from an
 * address, behind Save's ▾ for one from this computer, and once they are saved from the name. */
export async function saveAlone(page: Page): Promise<void> {
  const label = "Save the notes and decoders on their own…";
  const save = page.locator("#save");
  if (!(await save.isVisible())) await fromName(page, label);
  else if (/^Save the notes and decoders as /.test((await save.getAttribute("title"))!)) await save.click();
  else await fromPageMenu(page, "stage", label);
}
