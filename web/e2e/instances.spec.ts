// Elements that show one recording share its list of bundled annotations.

import { existsSync } from "node:fs";
import { test, expect, type Page } from "@playwright/test";

const BUNDLE = "fixtures/identify-swd.bundle.tickwave";
const NEEDS = "needs target/release/tickwave: scripts/generate.ts writes the recording with it";

type Asked = { op: string; key: string };

/** The requests the page makes of the reading worker, in order. */
async function asked(page: Page): Promise<() => Promise<Asked[]>> {
  await page.addInitScript(() => {
    const log: unknown[] = ((window as unknown as { __asked: unknown[] }).__asked = []);
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; requests?: unknown[] }, ...rest: unknown[]) {
      log.push(...(m?.op === "batch" ? m.requests! : [m]));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof post;
  });
  return () => page.evaluate(() => (window as unknown as { __asked: Asked[] }).__asked.map(({ op, key }) => ({ op, key })));
}

const drew = (page: Page, id = "v") => expect.poll(() => page.locator(`#${id}`).evaluate((v) => v.shadowRoot!.querySelector("canvas")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
const settled = (page: Page, id = "v") => page.locator(`#${id}`).evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());

test("a view and the references to its recording read its bundled annotations once between them", async ({ page }) => {
  test.skip(!existsSync(BUNDLE), NEEDS);
  const log = await asked(page);
  const reads = async () => (await log()).filter((m) => m.op === "bundled").length;
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}`);
  await drew(page);
  await settled(page);
  const ref = page.locator("tickwave-ref");
  await ref.scrollIntoViewIfNeeded();
  await expect(ref).toHaveAttribute("aria-description", /./);
  const alone = await reads();
  await page.evaluate(() => {
    const r = document.querySelector("tickwave-ref")!;
    for (let i = 0; i < 12; i++) {
      const c = r.cloneNode(true) as Element;
      c.removeAttribute("aria-description");
      r.after(" ", c);
    }
  });
  await expect.poll(() => page.locator("tickwave-ref[aria-description]").count()).toBe(13);
  expect(await reads()).toBe(alone);
});
