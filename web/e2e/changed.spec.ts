// A recording replaced on the server while a page reads it: the view and the decode worker refuse
// the new version's bytes rather than draw them beside the old one's, and say to reload the page,
// which then reads the new version alone. One published again as it was, under another ETag and
// date, reads on. The server puts the other file in the first one's place once /__replace names the
// test's tag (e2e/server.ts, `then`).

import { existsSync } from "node:fs";
import { test, expect, type Page } from "@playwright/test";
import type { Hold } from "./decode-harness.ts";
import type { DecodePush } from "../src/decode/protocol.ts";

const LONG = "fixtures/swd-long.tickwave";
const RECORD = "fixtures/swd-long.record.tickwave";
const CHANGED = "changed on the server while it was read: reload the page";
/** 100 µs in the middle of swd-long, whose blocks a view of the whole of it doesn't read. */
const MIDDLE = [24_000_000, 24_100_000] as const;

/** A loaded machine takes seconds to start a page's second worker. */
const SOON = { timeout: 20_000 };

test.skip(!existsSync(LONG) || !existsSync(RECORD), "needs target/release/tickwave: scripts/generate.ts writes the recordings with it");

const tagOf = (name: string, info: { project: { name: string }; repeatEachIndex: number }) => `changed-${name}-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;

const replace = (tag: string) => fetch(`http://127.0.0.1:8124/__replace?tag=${tag}`);

/** Waits for view `#v` to draw and settle, with no notice. */
async function drawn(page: Page): Promise<void> {
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), SOON).not.toBe("");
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

const decoding = (page: Page) => page.locator("#v").evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length);

const requests = async (tag: string) => ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { url: string }[]).filter((e) => e.url.startsWith(`/${LONG}`)).length;

// A page on the recording's own site sees its size change; one on another site only its date.
for (const [where, site] of [
  ["its own site", ""],
  ["another site", "&site=http://127.0.0.1:8126"],
] as const) {
  const url = (tag: string, then: string) => `/e2e/pages/view.html?open&src=${LONG}${site}&tag=${tag}&then=/${then}`;

  test(`a recording on ${where}, replaced while a view shows it, isn't read further, and a reload reads the new one`, async ({ page }, info) => {
    const tag = tagOf(site ? "other" : "own", info);
    // Across sites the first read is from the start, and Chromium's cache would keep all of so short
    // a file from it.
    await page.goto(`${url(tag, RECORD)}${site ? "" : "&fresh"}`);
    await drawn(page);
    await replace(tag);
    await show(page, MIDDLE);
    await expect(notice(page)).toHaveText(`Data did not load: swd-long.tickwave ${CHANGED}`, SOON);
    await page.reload();
    await drawn(page);
    await show(page, MIDDLE);
    await drawn(page);
  });

  // The decode worker takes the end of the file from the viewer, and reads past the browser's cache.
  test(`a recording on ${where}, replaced after a view opened it, isn't decoded, and is after a reload`, async ({ page }, info) => {
    const tag = tagOf(site ? "decode-other" : "decode-own", info);
    await page.goto(`${url(tag, RECORD)}&fresh`);
    await drawn(page);
    await replace(tag);
    await decode(page);
    await expect(notice(page)).toContainText(`swd-long.tickwave ${CHANGED}`, SOON);
    await page.reload();
    await drawn(page);
    await decode(page);
    await show(page, MIDDLE);
    await expect.poll(() => decoding(page), SOON).toBe(1);
    await drawn(page);
  });

  // Chromium then asks for the end the shorter one had, and shows an answer from another site what
  // size that was.
  test(`a recording on ${where}, replaced by a longer one after a visit, opens on the next`, async ({ page, context }, info) => {
    const tag = tagOf(`longer-${site ? "other" : "own"}`, info);
    await page.goto(`${url(tag, RECORD)}&fresh=0`);
    await drawn(page);
    await replace(tag);
    const next = await context.newPage();
    await next.goto(`${url(tag, RECORD)}&fresh=0`);
    await drawn(next);
    await show(next, MIDDLE);
    await drawn(next);
  });

  test(`a recording on ${where}, from copies on several servers, is read and decoded`, async ({ page }, info) => {
    for (const copies of [2, 3]) {
      await page.goto(`${url(tagOf(`copies-${copies}-${site ? "other" : "own"}`, info), LONG)}&fresh&copies=${copies}`);
      await drawn(page);
      await show(page, MIDDLE);
      await drawn(page);
      await decode(page);
      await expect.poll(() => decoding(page), SOON).toBe(1);
      await drawn(page);
    }
  });

  for (const fresh of ["", "&fresh"]) {
    test(`a recording on ${where}, published again as it was, is read on and decoded${fresh && ", from a browser's cache that holds the first"}`, async ({ page }, info) => {
      const tag = tagOf(`again${fresh && "-fresh"}-${site ? "other" : "own"}`, info);
      await page.goto(`${url(tag, LONG)}${fresh}`);
      await drawn(page);
      await replace(tag);
      const before = await requests(tag);
      await show(page, MIDDLE);
      await drawn(page);
      await decode(page);
      await expect.poll(() => decoding(page), SOON).toBe(1);
      await drawn(page);
      expect(await requests(tag)).toBeGreaterThan(before);
    });

    test(`a recording on ${where}, published again as it was, opens for the next page${fresh && " from a browser's cache that holds the first"}`, async ({ page, context }, info) => {
      const tag = tagOf(`next${fresh && "-fresh"}-${site ? "other" : "own"}`, info);
      await page.goto(`${url(tag, LONG)}${fresh}`);
      await drawn(page);
      await replace(tag);
      const next = await context.newPage();
      await next.goto(`${url(tag, LONG)}${fresh}`);
      await drawn(next);
      await show(next, MIDDLE);
      await drawn(next);
    });
  }
}

test("a sidecar the browser's cache still holds is asked for again by the next page", async ({ page, context }, info) => {
  const tag = tagOf("sidecar", info);
  const sidecar = `fixtures/identify-swd.annotations.toml?tag=${tag}&fresh`;
  const asked = async () => ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { url: string }[]).filter((e) => e.url.startsWith("/fixtures/")).length;
  let before = 0;
  // Another page: a browser asks again by itself where one page loads an address twice.
  for (const p of [page, await context.newPage()]) {
    await p.goto(`/e2e/pages/view.html?open&annotations=${encodeURIComponent(sidecar)}`);
    await drawn(p);
    expect(await asked()).toBeGreaterThan(before);
    before = await asked();
  }
});

/** Binds a decode of the recording, puts `then` in its place, and binds one with a setting its decode
 * record doesn't hold, whose pass reads the channels from their start. Gives what the page is told
 * of a failure, and the bytes the passes read by themselves. */
async function pass(page: Page, tag: string, then: string, { more = "", swap = true } = {}) {
  await page.goto("/e2e/pages/decode.html");
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
  const bind = (name: string, settings: Record<string, number>) =>
    page.evaluate(
      async ([name, src, table]) => void (await (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind(name, src, [table], [])),
      [name, `/${RECORD}?tag=${tag}&then=/${then}${more}`, { id: "wire", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings }] as const,
    );
  await bind("a", {});
  if (swap) await replace(tag);
  await bind("b", { turnaround: 2 });
  return {
    failed: () =>
      page.evaluate(() => ((window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.pushes as DecodePush[]).filter((p) => p.push === "failed").map((p) => (p as { message: string }).message)),
    read: () => page.evaluate(async () => (await (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("b").fetched()).sync.bytes),
  };
}

test("a recording replaced while it is decoded: a forward pass's own reads are refused too", async ({ page }, info) => {
  const { failed } = await pass(page, tagOf("pass", info), LONG);
  await expect.poll(failed, SOON).not.toEqual([]);
  expect(await failed()).toEqual([expect.stringContaining(`swd-long.record.tickwave ${CHANGED}`)]);
});

test("a recording published again as it was while it is decoded: a forward pass reads on", async ({ page }, info) => {
  const { failed, read } = await pass(page, tagOf("pass-again", info), RECORD);
  // Both channels to their ends.
  await expect.poll(read, SOON).toBeGreaterThan(300_000);
  expect(await failed()).toEqual([]);
});

test("a recording decoded from copies on several servers: a forward pass reads on", async ({ page }, info) => {
  for (const copies of [2, 3]) {
    const { failed, read } = await pass(page, tagOf(`pass-copies-${copies}`, info), RECORD, { more: `&copies=${copies}`, swap: false });
    await expect.poll(read, SOON).toBeGreaterThan(300_000);
    expect(await failed()).toEqual([]);
  }
});

// Chromium then holds the first version's ranges, and has the server send all of the second.
test("a recording published again after a visit that decoded it: the next visit's pass doesn't download it whole", async ({ page, context }, info) => {
  const tag = tagOf("pass-visit", info);
  const first = await pass(page, tag, RECORD, { more: "&fresh=0", swap: false });
  await expect.poll(first.read, SOON).toBeGreaterThan(300_000);
  const statuses = async () => ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { url: string; status: number }[]).filter((e) => e.url.startsWith(`/${RECORD}`)).map((e) => e.status);
  const before = (await statuses()).length;
  await replace(tag);
  const next = await pass(await context.newPage(), tag, RECORD, { more: "&fresh=0" });
  await expect.poll(next.read, SOON).toBeGreaterThan(300_000);
  expect((await statuses()).slice(before)).not.toContain(200);
  expect(await next.failed()).toEqual([]);
});
