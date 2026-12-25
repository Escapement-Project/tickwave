// The decode worker's reads failing for a while, against the test server (`by=decode&after=N&fail=503`,
// then `/__up`): each is made again as a plot's row's is, three seconds after it failed, so the
// decode goes on by itself; the element says why meanwhile, takes that back once it has read, and
// `settled()` waits.

import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import type { Fetched } from "../src/decode/protocol.ts";
import type { Hold } from "./decode-harness.ts";

type View = HTMLElement & { settled(): Promise<void>; window: { start: number; end: number }; setWindow(a: number, b: number): void; recipe: string; readonly decoders: { id: string }[] };

const SERVER = "http://127.0.0.1:8124";
/** A read's wait before it is made again, and some room. */
const AGAIN = { timeout: 15_000 };

const tagOf = (info: TestInfo) => `retry-${info.testId}-${info.repeatEachIndex}-${Date.now()}`;

/** The decode worker's reads that failed. */
const failures = async (tag: string) =>
  ((await (await fetch(`${SERVER}/__log?tag=${tag}`)).json()) as { url: string; status: number }[]).filter((e) => e.url.includes(".tickwave") && e.status === 503).length;

/** Waits until a read that failed has been made again. */
async function failing(tag: string): Promise<void> {
  const n = await failures(tag);
  await expect.poll(() => failures(tag), AGAIN).toBeGreaterThan(n);
}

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
  await failing(tag);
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

// Two decoders of swd-long, each on a channel of its own, and the reads of one channel's blocks
// refused. What UART makes of an SWD line is no matter: it reads the whole of it.
const TWO = "fixtures/swd-long.tickwave";
const uart = (id: string, line: string) =>
  `\n[[decode]]\nid = "${id}"\ndecoder = "uart"\nversion = 1\ninputs = { line = "${line}" }\n\n[decode.settings]\nbaud = 4000000\n`;
const CLOCK = uart("clock", "SWCLK");
const DATA = uart("data", "SWDIO");
/** Half way in, where a window needs none of the pass's reads. */
const MID = "window=24000000%2024200000";

const sidecar = (tables: string) => {
  const info = execFileSync(resolve(import.meta.dirname, "../../target/release/tickwave"), ["info", resolve(import.meta.dirname, "..", TWO)], { encoding: "utf8" });
  return `format = "tickwave-annotations/1.1"\nrecording_id = "${/blake3:[0-9a-f]{64}/.exec(info)![0]}"\n${tables}`;
};

/** view.html over `TWO` with decoders `tables`, its sidecar's. */
async function decoding(page: Page, tag: string, tables: string): Promise<Locator> {
  await page.route("**/fixtures/two.annotations.toml", (r) => r.fulfill({ contentType: "text/plain", body: sidecar(tables) }));
  await page.goto(`/e2e/pages/view.html?open&src=${TWO}&annotations=fixtures/two.annotations.toml&${MID}&tag=${tag}&by=decode`);
  return page.locator("#v");
}

/** Whether the view's pass has read the whole capture. */
const passed = (v: Locator) => expect(line(v)).toHaveText(/^Decoded from the start/, { timeout: 30_000 });

type Range = [from: number, to: number];

/** What the decode worker reads for decoders `tables` alone, the whole capture through. */
async function readFor(page: Page, tag: string, tables: string): Promise<Range[]> {
  const v = await decoding(page, tag, tables);
  await passed(v);
  const log = (await (await fetch(`${SERVER}/__log?tag=${tag}`)).json()) as { range: string | null; decodes: boolean }[];
  return log.flatMap((e): Range[] => {
    const m = /^bytes=(\d+)-(\d+)$/.exec((e.decodes && e.range) || "");
    return m ? [[Number(m[1]), Number(m[2]) + 1]] : [];
  });
}

/** Has the decode worker's reads of SWDIO's blocks refused for `tag`: what `DATA` alone reads that
 * `CLOCK` alone doesn't. */
async function refuseData(page: Page, tag: string): Promise<void> {
  const others = await readFor(page, `${tag}-clock`, CLOCK);
  const blocks = (await readFor(page, `${tag}-data`, DATA)).filter(([from, to]) => !others.some(([a, b]) => from < b && to > a));
  expect(blocks.length).toBeGreaterThan(5);
  await fetch(`${SERVER}/__refuse?tag=${tag}&ranges=${blocks.map((b) => b.join("-")).join(",")}`);
}

test("a decoder taken out takes its failing reads with it: the other decodes, the view settles and says nothing of them", async ({ page }, info) => {
  const tag = tagOf(info);
  await refuseData(page, tag);
  const v = await decoding(page, tag, CLOCK + DATA);
  await expect(notice(v)).toContainText("swd-long.tickwave: HTTP 503");
  await failing(tag);
  await v.evaluate((v, t) => void ((v as View).recipe = t), CLOCK);
  await expect.poll(() => v.evaluate((v) => (v as View).decoders.map((d) => d.id))).toEqual(["clock"]);
  await v.evaluate((v) => (v as View).settled());
  await expect(notice(v)).toBeHidden(AGAIN);
  await passed(v);
  // Longer than a read waits to be made again.
  const n = await failures(tag);
  await page.waitForTimeout(4000);
  expect(await failures(tag)).toBe(n);
});

test("a view whose decoder's channel can't be read holds up no other view of the recording", async ({ page }, info) => {
  const tag = tagOf(info);
  await refuseData(page, tag);
  const v = await decoding(page, tag, DATA);
  await expect(notice(v)).toContainText("swd-long.tickwave: HTTP 503");
  await page.route("**/fixtures/other.annotations.toml", (r) => r.fulfill({ contentType: "text/plain", body: sidecar(CLOCK) }));
  await page.evaluate(() => {
    const other = document.querySelector("#v")!.cloneNode() as HTMLElement;
    other.id = "other";
    other.setAttribute("annotations", "../../fixtures/other.annotations.toml");
    other.addEventListener("tickwave-error", () => (other.dataset.failed = ""));
    document.querySelector("#here")!.prepend(other);
  });
  const other = page.locator("#other");
  await other.evaluate((v) => (v as View).settled());
  await passed(other);
  // The first one's reads still fail, and none of that was said of this one's.
  await expect(notice(v)).toContainText("HTTP 503");
  await expect(notice(other)).toBeHidden();
  await expect(other).not.toHaveAttribute("data-failed");
});

test("while a session's reads fail, another's hold the worker up for none of theirs: they are read ahead", async ({ page }, info) => {
  const tag = tagOf(info);
  await refuseData(page, tag);
  await page.goto("/e2e/pages/decode.html");
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
  const bind = (id: string, line: string) =>
    page.evaluate(
      ([id, line, src]) =>
        (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind(id, src, [{ id, decoder: "uart", version: 1, label: null, inputs: { line }, settings: { baud: 4_000_000 } }], []),
      [id, line, `/${TWO}?tag=${tag}`] as const,
    );
  const fetched = (id: string): Promise<Fetched> => page.evaluate((id) => (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get(id).fetched(), id);
  await bind("data", "SWDIO");
  await expect.poll(() => failures(tag)).toBeGreaterThan(0);
  const before = await fetched("data");
  await bind("clock", "SWCLK");
  const over = () =>
    page.evaluate(() => {
      const { get, pushes } = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode;
      return pushes.some((p) => p.push === "progress" && p.key === get("clock").key && p.progress[0].over);
    });
  await expect.poll(over, { timeout: 30_000 }).toBe(true);
  const after = await fetched("clock");
  // The store counts for both. One can go between a read's wait and its next failing.
  expect(after.sync.requests - before.sync.requests).toBeLessThan(10);
  expect(after.ahead.requests - before.ahead.requests).toBeGreaterThan(50);
});
