// The decode worker's reads failing for a while, against the test server (`by=decode&after=N&fail=503`,
// then `/__up`): each is made again as a plot's row's is, three seconds after it failed, so the
// decode goes on by itself; the element says why meanwhile, takes that back once it has read, and
// `settled()` waits.

import { test, expect, type Locator, type TestInfo } from "@playwright/test";

type View = HTMLElement & { settled(): Promise<void>; window: { start: number; end: number }; setWindow(a: number, b: number): void };

const SERVER = "http://127.0.0.1:8124";
/** A read's wait before it is made again, and some room. */
const AGAIN = { timeout: 15_000 };

const tagOf = (info: TestInfo) => `retry-${info.testId}-${info.repeatEachIndex}-${Date.now()}`;

/** The decode worker's reads that failed. */
const failures = async (tag: string) =>
  ((await (await fetch(`${SERVER}/__log?tag=${tag}`)).json()) as { url: string; status: number }[]).filter((e) => e.url.includes(".tickwave") && e.status === 503).length;

/** The recording's reads are answered from now on. */
const up = (tag: string) => fetch(`${SERVER}/__up?tag=${tag}`);

/** Whether `settled()`, asked for now, has resolved, as the function returned says whenever called. */
async function settling(v: Locator): Promise<() => Promise<boolean>> {
  await v.evaluate((v) => {
    v.dataset.settled = "no";
    void (v as View).settled().then(() => (v.dataset.settled = "yes"));
  });
  return () => v.evaluate((v) => v.dataset.settled === "yes");
}

const notice = (v: Locator) => v.locator("[part=notice]");
const line = (v: Locator) => v.locator(".record-line");

/** Waits until reads have failed at least twice more, a retry among them, `settled()` pending all
 * the while, then has them answered. */
async function outage(tag: string, settled: () => Promise<boolean>): Promise<void> {
  const n = await failures(tag);
  await expect.poll(() => failures(tag), AGAIN).toBeGreaterThan(n);
  expect(await settled()).toBe(false);
  await up(tag);
}

test("a pass goes on by itself once a read of it that fails is answered, the view saying why until then", async ({ page }, info) => {
  const tag = tagOf(info);
  // Past the bind's reads and the window's, within the pass's.
  await page.goto(`/e2e/pages/view.html?open&src=fixtures/swd-long.bundle.tickwave&tag=${tag}&by=decode&after=60&fail=503`);
  const v = page.locator("#v");
  await expect(notice(v)).toContainText("swd-long.bundle.tickwave: HTTP 503");
  await expect(line(v)).toContainText(/ [1-9]\d* %/);
  await outage(tag, await settling(v));
  await expect(notice(v)).toBeHidden(AGAIN);
  await v.evaluate((v) => (v as View).settled());
  await expect(line(v)).not.toContainText("%", AGAIN);
});

test("a decode whose bind fails binds by itself once its reads are answered, the rows drawn meanwhile", async ({ page }, info) => {
  const tag = tagOf(info);
  await page.goto(`/e2e/pages/view.html?open&src=fixtures/swd-long.bundle.tickwave&tag=${tag}&by=decode&after=0&fail=503`);
  const v = page.locator("#v");
  await expect(notice(v)).toContainText("swd-long.bundle.tickwave: HTTP 503");
  await expect.poll(() => v.evaluate((v) => (v as View).window !== null)).toBe(true);
  await expect(v.locator(".track-name")).toHaveCount(0);
  await outage(tag, await settling(v));
  await expect(v.locator(".track-name")).not.toHaveCount(0, AGAIN);
  await v.evaluate((v) => (v as View).settled());
  await expect(notice(v)).toBeHidden();
});

// Its fold reads the recording alone, or takes what the view's decode walks.
for (const [table, after] of [
  ["clock", 0],
  ["clock", 6],
  ["transfers", 60],
] as const) {
  test(`a persistence view's fold, ${table}, goes on by itself once reads that fail past ${after} are answered`, async ({ page }, info) => {
    const tag = tagOf(info);
    await page.goto(`/e2e/pages/view.html?open&src=fixtures/persistence.bundle.tickwave&persistence=${table}&tag=${tag}&by=decode&after=${after}&fail=503`);
    const v = page.locator("#v");
    await v.evaluate((v) => v.addEventListener("tickwave-persistence", (e) => (v.dataset.complete = String((e as CustomEvent<{ complete: boolean }>).detail.complete))));
    await expect(notice(v)).toContainText("persistence.bundle.tickwave: HTTP 503");
    await outage(tag, await settling(v));
    await v.evaluate((v) => (v as View).settled());
    await expect(v).toHaveAttribute("data-complete", "true");
    await expect(notice(v)).toBeHidden(AGAIN);
  });
}

test("a view moved while its decode's reads fail makes each read no more than once in three seconds", async ({ page }, info) => {
  const tag = tagOf(info);
  await page.goto(`/e2e/pages/view.html?open&src=fixtures/swd-long.bundle.tickwave&window=24000000%2024200000&tag=${tag}&by=decode&after=60&fail=503`);
  const v = page.locator("#v");
  await expect(notice(v)).toContainText("swd-long.bundle.tickwave: HTTP 503");
  const [n, t0] = [await failures(tag), Date.now()];
  // Each move shows ticks none has shown.
  for (let k = 1; k <= 20; k++) {
    await v.evaluate((v, k) => {
      const { start, end } = (v as View).window;
      (v as View).setWindow(start + k * (end - start), end + k * (end - start));
    }, k);
    await page.waitForTimeout(100);
  }
  const waits = Math.ceil((Date.now() - t0) / 3000);
  // The pass's read and a window's few, side by side, each time the wait is over.
  expect((await failures(tag)) - n).toBeLessThanOrEqual(waits * 6);
  await up(tag);
  await v.evaluate((v) => (v as View).settled());
  await expect(notice(v)).toBeHidden(AGAIN);
});

test("an inset of a decoded item whose reads fail draws it once they are answered, laid out once", async ({ page }, info) => {
  const tag = tagOf(info);
  const at = "/e2e/pages/inset.html?src=fixtures/swd-long-aliases.bundle.tickwave&annotation=late-read";
  const v = page.locator("#i");
  const height = () => v.evaluate((v) => parseFloat(v.shadowRoot!.querySelector("canvas")!.style.height));
  await page.goto(at);
  await v.evaluate((v) => (v as View).settled());
  const whole = await height();
  await page.goto(`${at}&tag=${tag}&by=decode&after=0&fail=503`);
  await expect(notice(v)).toContainText("swd-long-aliases.bundle.tickwave: HTTP 503");
  await outage(tag, await settling(v));
  expect(await height()).toBeNaN();
  await v.evaluate((v) => (v as View).settled());
  expect(await height()).toBe(whole);
  await expect(notice(v)).toBeHidden(AGAIN);
});
