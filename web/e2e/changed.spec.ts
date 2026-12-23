// A recording replaced on the server while a page reads it: the view and the decode worker refuse
// the new version's bytes rather than draw them beside the old one's, and say to reload the page,
// which then reads the new version alone. The server puts the other file in the first one's place
// once /__replace names the test's tag (e2e/server.ts, `then`).

import { existsSync } from "node:fs";
import { test, expect, type Page } from "@playwright/test";
import type { Hold } from "./decode-harness.ts";
import type { DecodePush } from "../src/decode/protocol.ts";

const LONG = "fixtures/swd-long.tickwave";
const RECORD = "fixtures/swd-long.record.tickwave";
const CHANGED = "changed on the server while it was read: reload the page";
/** 100 µs in the middle of swd-long, whose blocks a view of the whole of it doesn't read. */
const MIDDLE = [24_000_000, 24_100_000] as const;

test.skip(!existsSync(LONG) || !existsSync(RECORD), "needs target/release/tickwave: scripts/generate.ts writes the recordings with it");

const tagOf = (name: string, info: { project: { name: string }; repeatEachIndex: number }) => `changed-${name}-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;

const replace = (tag: string) => fetch(`http://127.0.0.1:8124/__replace?tag=${tag}`);

/** Waits for view `#v` to draw and settle, with no notice. */
async function drawn(page: Page): Promise<void> {
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await expect(view.locator('[part="notice"]')).toBeHidden();
}

const show = (page: Page, [start, end]: readonly [number, number]) =>
  page.locator("#v").evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end] as const);

const decode = (page: Page) =>
  page.locator("#v").evaluate((v) => {
    (v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
  });

const notice = (page: Page) => page.locator('#v [part="notice"]');

for (const [where, site, then] of [
  // Another recording, which a page on its site knows by its size too.
  ["its own site", "", `/${RECORD}`],
  // The same bytes under another date, all a page on another site can see of it.
  ["another site", "&site=http://127.0.0.1:8126", `/${LONG}`],
] as const) {
  test(`a recording on ${where}, replaced while a view shows it, isn't read further, and a reload reads the new one`, async ({ page }, info) => {
    const tag = tagOf(site ? "other" : "own", info);
    // Across sites the first read is from the start, and Chromium's cache would keep all of so short
    // a file from it.
    await page.goto(`/e2e/pages/view.html?open&src=${LONG}${site}&tag=${tag}&then=${then}${site ? "" : "&fresh"}`);
    await drawn(page);
    await replace(tag);
    await show(page, MIDDLE);
    await expect(notice(page)).toHaveText(`Data did not load: swd-long.tickwave ${CHANGED}`);
    await page.reload();
    await drawn(page);
    await show(page, MIDDLE);
    await drawn(page);
  });

  // The decode worker takes the end of the file from the viewer, and reads past the browser's cache.
  test(`a recording on ${where}, replaced after a view opened it, isn't decoded, and is after a reload`, async ({ page }, info) => {
    const tag = tagOf(site ? "decode-other" : "decode-own", info);
    await page.goto(`/e2e/pages/view.html?open&src=${LONG}${site}&tag=${tag}&then=${then}&fresh`);
    await drawn(page);
    await replace(tag);
    await decode(page);
    await expect(notice(page)).toContainText(`swd-long.tickwave ${CHANGED}`);
    await page.reload();
    await drawn(page);
    await decode(page);
    await show(page, MIDDLE);
    await expect.poll(() => page.locator("#v").evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(1);
    await drawn(page);
  });
}

test("a recording replaced while it is decoded: a forward pass's own reads are refused too", async ({ page }, info) => {
  const tag = tagOf("pass", info);
  await page.goto("/e2e/pages/decode.html");
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
  const bind = (name: string, settings: Record<string, number>) =>
    page.evaluate(
      async ([name, src, table]) => void (await (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind(name, src, [table], [])),
      [name, `/${RECORD}?tag=${tag}&then=/${LONG}`, { id: "wire", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings }] as const,
    );
  await bind("a", {});
  await replace(tag);
  // Not what the decode record holds: the pass reads the channels from their start.
  await bind("b", { turnaround: 2 });
  const failed = () =>
    page.evaluate(() => ((window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.pushes as DecodePush[]).filter((p) => p.push === "failed").map((p) => (p as { message: string }).message));
  await expect.poll(failed).not.toEqual([]);
  expect(await failed()).toEqual([expect.stringContaining(`swd-long.record.tickwave ${CHANGED}`)]);
});
