// What the page says of a recording merged from two sources, which ticks finer than either: each
// time to a tick its reading's source has. identify-swd at 1 GHz and the energy capture at 96 MHz
// make an axis of 12 GHz, a tick of 1/12 ns.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test, expect, type Page, type TestInfo } from "@playwright/test";
import { notesBeside } from "./lists.ts";
import { details, inHead, openList, rows } from "./shelf.ts";

/** Serves the merge beside the fixtures as merged.tickwave, and `annotation`, a TOML table's lines,
 * as its sidecar. */
async function merged(page: Page, info: TestInfo, annotation: string): Promise<void> {
  const file = info.outputPath("merged.tickwave");
  const tickwave = (...args: string[]) => execFileSync("../target/release/tickwave", args, { stdio: ["ignore", "pipe", "ignore"], encoding: "utf8" });
  tickwave("merge", "fixtures/identify-swd.tickwave", "fixtures/energy.tickwave", "-o", file);
  const id = /blake3:[0-9a-f]{64}/.exec(tickwave("info", file))![0];
  await page.route((u) => u.pathname.endsWith("/merged.tickwave"), (r) => r.fulfill({ body: readFileSync(file) }));
  await page.route((u) => u.pathname.endsWith("/merged.annotations.toml"), (r) => r.fulfill({ body: `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n\n[[annotation]]\n${annotation}\n` }));
}

test("an inset says how far in a pulse starts to its channel's tick", async ({ page }, info) => {
  // DIO0 is high from 100,000 to 200,000 of its source's ticks, 12,500,000 of the axis's on. From
  // the annotation's start that is 1.03166608 ms, and a tick of 96 MHz carries 10 ns.
  await merged(page, info, 'id = "a"\nstart = 120007\nend = 60000000\nchannels = ["DIO0"]\nkind = "k"');
  await page.goto("/e2e/pages/inset.html?src=fixtures/merged.tickwave&annotations=fixtures/merged.annotations.toml&annotation=a&channels=DIO0");
  const inset = page.locator("#i");
  await expect(inset.locator("figcaption")).toHaveText(/a/, { timeout: 20_000 });
  await expect.poll(async () => (await inset.locator("canvas").boundingBox())?.height ?? 0).toBeGreaterThan(20);
  // A third of the way across, in the pulse, once the inset has its data.
  await expect(async () => {
    const box = (await inset.locator("canvas").boundingBox())!;
    await page.mouse.move(0, 0);
    await page.mouse.move(box.x + box.width * 0.33, box.y + box.height * 0.5);
    await expect(inset.locator(".foot")).toContainText("starts 1.03167\u00a0ms in", { timeout: 1000 });
  }).toPass({ timeout: 20_000 });
});

test("the annotation editor lists times to the finest source's tick", async ({ page }, info) => {
  // 120,007 and 360,011 ticks are 10.00058 and 30.00092 µs.
  await merged(page, info, 'id = "one"\nstart = 120007\nend = 360011\nlabel = "a note"');
  await page.goto("/dist/site/open.html?src=fixtures/merged.tickwave&annotations=fixtures/merged.annotations.toml");
  await notesBeside(page);
  await expect(page.locator(".when")).toHaveText(["10.001\u00a0µs to 30.001\u00a0µs"]);
});

test("the time of an edge in the list of pairs reads to its own channel's tick, though the other's is finer", async ({ page }, info) => {
  // DIO0's rise is 1.0416667 ms in, by a clock of 96 MHz: its tick carries 10 ns, and identify-swd's 1.
  await merged(page, info, 'id = "a"\nstart = 1\nend = 2');
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/merged.tickwave&channels=DIO0,SWCLK");
  const view = page.locator("#v");
  await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  await openList(view, "pairs");
  await inHead(view, "wire 0").selectOption({ label: "DIO0" });
  await inHead(view, "wire 1").selectOption({ label: "DIO0" });
  await inHead(view, "kind 1").selectOption("fall");
  await expect(rows(view)).toHaveCount(3);
  const row = rows(view).nth(1);
  await expect(row.locator(".time")).toHaveText("1.04167\u00a0ms");
  await row.click();
  await expect(details(view).locator(".cells .cell").first()).toContainText("1.04167\u00a0ms");
});
