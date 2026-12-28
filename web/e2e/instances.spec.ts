// Each open recording has an instance of the decoder's module of its own, in the one worker: a trap
// ends that recording alone, and one that nothing shows any more closes. Elements that show one
// recording share its list of bundled annotations.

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

/** `wasm` with a memory that grows by `pages` at most: its memory section states no most. */
function capped(wasm: Buffer, pages: number): Buffer {
  const leb = (n: number): number[] => (n < 128 ? [n] : [(n & 127) | 128, ...leb(n >>> 7)]);
  let p = 8;
  const u = () => {
    let [n, shift, b] = [0, 0, 0];
    do {
      b = wasm[p++];
      n |= (b & 127) << shift;
      shift += 7;
    } while (b & 128);
    return n;
  };
  for (;;) {
    const from = p;
    const id = wasm[p++];
    const to = u() + p;
    if (id === 5) {
      expect([u(), wasm[p++]], "one memory, with no most").toEqual([1, 0]);
      const least = u();
      const body = [1, 1, ...leb(least), ...leb(least + pages)];
      return Buffer.concat([wasm.subarray(0, from), Buffer.from([5, ...leb(body.length), ...body]), wasm.subarray(to)]);
    }
    p = to;
  }
}

const notice = (page: Page, id = "v") => page.locator(`#${id} [part="notice"]`);
const drew = (page: Page, id = "v") => expect.poll(() => page.locator(`#${id}`).evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
const settled = (page: Page, id = "v") => page.locator(`#${id}`).evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const show = (page: Page, id: string, start: number, end: number) =>
  page.locator(`#${id}`).evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end] as const);

/** Puts another open view on the page, `#other`. */
const add = (page: Page, src: string) =>
  page.evaluate((src) => {
    const v = document.createElement("tickwave-view");
    v.id = "other";
    v.setAttribute("src", `../../${src}`);
    v.setAttribute("open", "");
    document.getElementById("here")!.append(v);
  }, src);

test("a recording the decoder stops on says so, and the page's others read on", async ({ page }) => {
  test.skip(!existsSync(BUNDLE), NEEDS);
  // The bundle's annotations need more than this. The other recording doesn't, but it needs more than a
  // trap would leave of one memory for both.
  await page.route("**/dist/tickwave.wasm", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, body: capped(await response.body(), 10) });
  });
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}`);
  await drew(page);
  await expect(notice(page)).toHaveText(/identify-swd\.bundle\.tickwave: the decoder stopped on it \(.*\)/);
  await add(page, "fixtures/identify-swd.tickwave");
  await drew(page, "other");
  // One whose read failed never settles.
  await Promise.race([settled(page, "other"), page.waitForTimeout(5000)]);
  await expect(notice(page, "other")).toHaveText("");
  // The first still reads what it can hold.
  await show(page, "v", 380_000_000, 380_100_000);
  await settled(page);
});

test("a recording closes a while after nothing shows it, and reads on when it is shown again", async ({ page }) => {
  test.slow();
  const log = await asked(page);
  const closes = async () => (await log()).filter((m) => m.op === "close").length;
  await page.goto("/e2e/pages/view.html?open");
  await drew(page);
  await settled(page);
  // One of the two showing it goes: it stays open for the other.
  await add(page, "fixtures/identify-swd.tickwave");
  await drew(page, "other");
  await page.locator("#other").evaluate((v) => v.remove());
  await page.waitForTimeout(11_000);
  expect(await closes()).toBe(0);
  await page.locator("#v").evaluate((v) => v.removeAttribute("open"));
  await expect.poll(closes, { timeout: 15_000 }).toBe(1);
  const read = (await log()).length;
  // A view of its own, as the one before kept what it drew.
  await add(page, "fixtures/identify-swd.tickwave");
  await drew(page, "other");
  await show(page, "other", 380_000_000, 380_100_000);
  await settled(page, "other");
  await expect(notice(page, "other")).toBeHidden();
  expect((await log()).slice(read).map((m) => m.op)).toContain("edges");
});

test("a reference's popover holds its recording open only while it shows", async ({ page }) => {
  test.slow();
  const log = await asked(page);
  const closes = async () => (await log()).filter((m) => m.op === "close").length;
  await page.goto("/e2e/pages/view.html?near&below&src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  const ref = page.locator("tickwave-ref");
  await ref.hover();
  await expect(ref.locator("tickwave-inset canvas")).toBeVisible();
  await page.waitForTimeout(11_000);
  expect(await closes()).toBe(0);
  await page.mouse.move(600, 600);
  await expect(ref.locator("tickwave-inset canvas")).toBeHidden();
  await expect.poll(closes, { timeout: 15_000 }).toBe(1);
});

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
