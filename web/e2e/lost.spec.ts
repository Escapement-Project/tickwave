// Requests that a server never answers, and an address that leads to another site: a view reads on.
// The tests' server holds a read for `stall` milliseconds, longer than a test waits (e2e/server.ts).

import { existsSync } from "node:fs";
import { test, expect, type Page } from "@playwright/test";

const LONG = "fixtures/swd-long.tickwave";
const [FIRST, SECOND] = [
  [12_000_000, 12_100_000],
  [36_000_000, 36_100_000],
] as const;
const FOR_GOOD = 300_000;

test.skip(!existsSync(LONG), "needs target/release/tickwave: scripts/generate.ts writes the recording with it");

const tagOf = (name: string, info: { project: { name: string }; repeatEachIndex: number }) => `lost-${name}-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
const address = (tag: string, more: string) => `/e2e/pages/view.html?open&src=${LONG}&tag=${tag}${more}`;
const notice = (page: Page) => page.locator('#v [part="notice"]');
const drew = (page: Page) => expect.poll(() => page.locator("#v").evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
const show = (page: Page, [start, end]: readonly [number, number]) =>
  page.locator("#v").evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end] as const);
const settled = (page: Page) => page.locator("#v").evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const requests = async (tag: string) => ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { url: string; range: string | null; port: number }[]).filter((e) => e.url.startsWith(`/${LONG}`));

for (const [where, site] of [
  ["its own site", ""],
  ["another site", "&site=http://127.0.0.1:8126"],
] as const) {
  test(`a recording on ${where} whose first read is never answered says it is still loading, and opens`, async ({ page }, info) => {
    const tag = tagOf(site ? "open-other" : "open-own", info);
    // The first for good, and the second of it for a moment more.
    await page.goto(address(tag, `${site}&after=0&until=2&stall=7000`));
    await expect(notice(page)).toHaveText("Still loading after 5 s.", { timeout: 15_000 });
    await drew(page);
    await settled(page);
    await expect(notice(page)).toBeHidden();
  });

  test(`a recording on ${where}: a read never answered holds no other, and comes by itself`, async ({ page }, info) => {
    test.slow();
    const plain = tagOf(site ? "plain-other" : "plain-own", info);
    await page.goto(address(plain, `${site}&fresh`));
    await drew(page);
    await settled(page);
    const n = (await requests(plain)).length;
    const tag = tagOf(site ? "held-other" : "held-own", info);
    await page.goto(address(tag, `${site}&fresh&after=${n}&until=${n + 1}&stall=${FOR_GOOD}`));
    await drew(page);
    await settled(page);
    await show(page, FIRST);
    await expect.poll(async () => (await requests(tag)).length).toBe(n + 1);
    // Chromium holds a request for the same address up to 20 s behind it.
    const began = Date.now();
    await show(page, SECOND);
    await settled(page);
    expect(Date.now() - began).toBeLessThan(15_000);
    await show(page, FIRST);
    await settled(page);
    await expect(notice(page)).toBeHidden();
  });
}

test("a read whose answer stops half way says so after a while, and comes when the view asks again", async ({ page }, info) => {
  test.slow();
  const plain = tagOf("plain-half", info);
  await page.goto(address(plain, ""));
  await drew(page);
  await settled(page);
  const n = (await requests(plain)).length;
  await page.goto(address(tagOf("half", info), `&after=${n}&until=${n + 1}&half`));
  await drew(page);
  await settled(page);
  await show(page, FIRST);
  await expect(notice(page)).toHaveText("Data did not load: swd-long.tickwave: 127.0.0.1:8124 sent nothing more for 30 s", { timeout: 60_000 });
  await page.waitForTimeout(3000);
  await page.locator("#v .drawing").hover();
  await settled(page);
  await expect(notice(page)).toBeHidden();
});

test("a recording whose address on the page's site leads to another site opens, is read and is decoded", async ({ page }, info) => {
  const tag = tagOf("leads", info);
  await page.goto(address(tag, "&leads"));
  await drew(page);
  await show(page, FIRST);
  await settled(page);
  await page.locator("#v").evaluate((v) => {
    (v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
  });
  // A pass reads the channels, by requests that a preflight would stop.
  await expect.poll(() => page.locator("#v").evaluate((v) => (v as unknown as { decoders: { from: string }[] }).decoders.map((d) => d.from)), { timeout: 20_000 }).toEqual(["pass"]);
  await settled(page);
  await expect(notice(page)).toBeHidden();
  expect((await requests(tag)).every((r) => r.port === 8126)).toBe(true);
});
