// What a reader sees of a note without the editor: at the pointer, and in the panel's Selected.

import { expect, test, type Locator, type Page } from "@playwright/test";

const SITE = "/dist/site/";
const TEXT = "A DP read of DPIDR. The probe drives the request; the target drives the acknowledge and the data, 0x6BA02477.";
const LABEL = "Reading the debug port's ID register";

/** The Open page at identify-swd's note `dpidr-read`, and the point in the lane where it says `label`. */
async function atNote(page: Page, label = LABEL): Promise<{ view: Locator; x: number; y: number }> {
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read`);
  const view = page.locator("tickwave-view");
  await expect(view.locator(".steps .count")).toHaveText(/ of /);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const box = (await view.locator(".plot").boundingBox())!;
  for (let y = box.y + 6; y < box.y + 90; y += 8) {
    for (const f of [0.5, 0.4, 0.3, 0.6]) {
      const x = box.x + box.width * f;
      await page.mouse.move(x, y);
      if ((await view.locator(".reading").textContent())?.includes(label)) return { view, x, y };
    }
  }
  throw new Error(`no note says ${label}`);
}

test("a note says its time, its label and its text at the pointer, and in the panel once clicked", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const { view, x, y } = await atNote(page);
  const lines = view.locator(".reading > div");
  await expect(lines).toHaveCount(2);
  await expect(lines.first()).toHaveText(/^377\.094557\sms to 377\.\d{6}\sms · Reading the debug port's ID register$/);
  await expect(lines.last()).toHaveText(TEXT);
  // Shown by the page's address, it opened no panel.
  const panel = view.locator(".panel");
  await expect(panel).toBeHidden();
  await page.mouse.click(x, y);
  await expect(panel.getByRole("tab", { name: "Selected" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator(".heading")).toHaveText(LABEL);
  await expect(panel.locator(".words")).toHaveText(TEXT);
  await expect(panel.locator(".citation")).toHaveText("dpidr-read");
  // Nor is it said twice: the pointer still lies on the note.
  await expect(view.locator(".reading")).toBeHidden();
  // An item selected takes its place, and the note shown again takes the item's.
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("swd/read/377094557"));
  await expect(panel.locator(".citation")).toHaveText("swd/read/377094557");
  await expect(panel.locator(".words")).toHaveCount(0);
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("dpidr-read"));
  await expect(panel.locator(".words")).toHaveText(TEXT);
});

test("a note clicked while the page edits the notes is read in the form, and opens no panel", async ({ page }) => {
  // Tall enough for the form to be in sight under the plot.
  await page.setViewportSize({ width: 1280, height: 1800 });
  const { view, x, y } = await atNote(page);
  await page.locator("#edit").click();
  await expect(page.locator("#notes .pick").first()).toBeVisible();
  await page.mouse.click(x, y);
  await expect(page.locator("#note-text")).toHaveValue(TEXT);
  await expect(view.locator(".panel")).toBeHidden();
  // Put away, the editor leaves the note to the panel again.
  await page.locator("#edit").click();
  await page.mouse.click(x, y);
  await expect(view.locator(".panel .words")).toHaveText(TEXT);
});

test("a note with no text to read opens no panel", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const { view, x, y } = await atNote(page, "request 0xA5");
  await expect(view.locator(".reading > div")).toHaveCount(1);
  await page.mouse.click(x, y);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start)).toBeGreaterThan(377_000_000);
  await expect(view.locator(".panel")).toBeHidden();
});
