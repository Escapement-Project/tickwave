// The decode worker (tickwave-decode-worker.js and tickwave-decode.wasm) through its page side, on
// e2e/pages/decode.html: recordings whose decode records the CLI wrote (scripts/generate.ts), the
// SWD capture's and the decoders' synthetic JTAG and cJTAG fixtures', and the SWD capture without
// one. No element draws them yet: each test asks the protocol directly.

import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parse } from "smol-toml";
import type { Analysis, Waiting } from "../src/annotations.ts";
import type { Hold } from "./decode-harness.ts";
import { withChanged, type Aliases, type AliasState, type Analyses, type Bound, type DecodePush, type DecodeWindow, type Fetched, type ItemKey, type LaneAnswer, type ListPage, type Selected, type Shape, type ListAsk, type Listed, type TextPage } from "../src/decode/protocol.ts";
import type { BindOptions } from "../src/decode/client.ts";

const PAGE = "/e2e/pages/decode.html";
const SWD = "/fixtures/decoding.record.tickwave";
/** 381 KB: its blocks lie past the 32 KiB an open reads first. */
const LONG = "/fixtures/swd-long.record.tickwave";
const JTAG = "/fixtures/jtag-dap.record.tickwave";
const CJTAG = "/fixtures/cjtag.record.tickwave";
const RECORDS = [SWD, LONG, JTAG, CJTAG].every((f) => existsSync(f.slice(1)));

/** The bundle's own table. */
const WIRE: Analysis[] = [{ id: "wire", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings: {} }];

/** A recipe beside the fixtures, as the viewer's sidecar read gives its tables. */
function recipe(name: string): Analysis[] {
  const toml = parse(readFileSync(`fixtures/${name}.recipe.toml`, "utf8")) as { decode: (Omit<Analysis, "label" | "settings"> & Partial<Analysis>)[] };
  return toml.decode.map((d) => ({ ...d, label: d.label ?? null, settings: d.settings ?? {} }));
}

/** The SWD capture's first read, at 377 ms, in a window of 300 µs. */
const READ: DecodeWindow = { start: 377_000_000, end: 377_300_000, width: 1200 };
/** 100 µs in the middle of swd-long. */
const MIDDLE: DecodeWindow = { start: 24_000_000, end: 24_100_000, width: 1200 };

const alias = (place: number, ref: string): Waiting => ({ place, alias: { id: `cited-${place}`, ref, label: "cited", kind: null, text: null, paint: null, values: null } });

test.skip(!RECORDS, "needs target/release/tickwave: scripts/generate.ts writes the records with it");

const tags = { n: 0 };
const tagged = (src: string) => {
  const tag = `decode-${process.pid}-${Date.now()}-${tags.n++}`;
  return { tag, src: `${src}?tag=${tag}` };
};

async function open(page: Page, url = PAGE): Promise<void> {
  await page.goto(url);
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
}

function bind(page: Page, name: string, src: string, tables: Analysis[], aliases: Waiting[] = [], options: BindOptions = {}, asFile = false): Promise<Bound> {
  return page.evaluate(
    ([name, src, tables, aliases, options, asFile]) => (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind(name, src, tables, aliases, options, asFile),
    [name, src, tables, aliases, options, asFile] as const,
  );
}

/** Calls `method` of recording `name`'s `Decoding` in the page. */
function ask<T>(page: Page, name: string, method: string, ...args: unknown[]): Promise<T> {
  return page.evaluate(
    ([name, method, args]) => {
      const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get(name) as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>;
      return d[method](...args);
    },
    [name, method, args] as const,
  ) as Promise<T>;
}

const pushes = (page: Page) => page.evaluate(() => (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.pushes as DecodePush[]);

/** The aliases of the recording bound as `name`: `bound`, its bind's, with each push of those that
 * changed since taken in. */
async function aliasesOf(page: Page, name: string, bound: Aliases): Promise<Aliases> {
  const key = await page.evaluate((name) => (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get(name).key, name);
  const changed = (await pushes(page)).filter((p): p is Extract<DecodePush, { push: "aliases" }> => p.push === "aliases" && p.key === key);
  return changed.reduce((a, p) => withChanged(a, p.changed), bound);
}

async function log(tag: string): Promise<{ port: number; url: string; range: string | null; status: number }[]> {
  return (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json();
}

test("a recording with a decode record binds from its tail and the record's head, and a window derives from what its plan fetched", async ({ page }) => {
  await open(page);
  const { tag, src } = tagged(LONG);
  const bound = await bind(page, "a", src, WIRE);
  expect(bound.analyses.record).toBe("read");
  expect(bound.analyses.analyses.map((a) => [a.id, a.held, a.record])).toEqual([["wire", true, "decode record: in use"]]);
  // The tail and the magic; the record's head is in the tail. Nothing of the channels.
  const opening = await log(tag);
  expect(opening.map((r) => r.range).sort()).toEqual(["bytes=-32768", "bytes=0-7"]);
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", MIDDLE);
  expect(lanes[0].provisional).toBe(false);
  expect(lanes[0].deriving).toBe(false);
  expect(lanes[0].items!.length).toBeGreaterThan(0);
  const fetched = await ask<Fetched>(page, "a", "fetched");
  expect(fetched.sync).toEqual({ requests: 0, bytes: 0 });
  expect(fetched.whole).toBe(false);
  const requests = await log(tag);
  expect(requests.length).toBe(fetched.ahead.requests);
  expect(requests.length).toBeGreaterThan(opening.length);
  for (const r of requests) expect([r.status, r.range]).toEqual([206, expect.stringMatching(/^bytes=/)]);
  expect(fetched.ahead.bytes).toBeLessThan(381_708 / 2 + 32_768);
});

test("a window over the wire block budget fetches no blocks, then zooming in fetches its items", async ({ page }) => {
  await open(page);
  await bind(page, "a", LONG, WIRE);
  // A width either side fits near the start. In the middle the same span needs 128 ranges.
  const wide = { start: 14_015_714, end: 26_026_120, width: 1000 };
  const counts = await ask<LaneAnswer[]>(page, "a", "window", wide);
  expect(counts[0].skipped).toBe(true);
  expect(counts[0].density).toBeDefined();
  const fetched = await ask<Fetched>(page, "a", "fetched");
  expect(fetched.lastWindow?.ahead).toEqual({ requests: 0, bytes: 0 });
  expect(fetched.sync.requests).toBe(0);
  const narrow = await ask<LaneAnswer[]>(page, "a", "window", MIDDLE);
  expect(narrow[0].items!.length).toBeGreaterThan(0);
  const first = await ask<LaneAnswer[]>(page, "a", "window", { ...wide, start: 0, end: wide.end - wide.start });
  expect(first[0].skipped).toBe(false);
  const again = await ask<LaneAnswer[]>(page, "a", "window", wide);
  expect(again[0].skipped).toBe(true);
});

test("a crowded window answers how many of each row's items start in each column, a narrow one its items with their labels, parts and paint", async ({ page }) => {
  await open(page);
  await bind(page, "a", SWD, WIRE);
  const whole = await ask<LaneAnswer[]>(page, "a", "window", { start: 0, end: 523_583_100, width: 400, columns: { x0: 0, per: 523_583_100 / 400, count: 400 } });
  expect(whole[0].items).toBeUndefined();
  const [transfers, parts] = whole[0].density!.rows;
  expect([transfers.lane, parts.lane]).toEqual([0, 1]);
  expect(transfers.counts).toHaveLength(400);
  const sum = (counts: readonly number[]) => counts.reduce((a, b) => a + b, 0);
  expect(sum(transfers.counts)).toBeGreaterThan(100);
  expect(sum(parts.counts)).toBeGreaterThan(sum(transfers.counts));
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", READ);
  const items = lanes[0].items!;
  for (const i of items) expect(i.start < READ.end && i.end >= READ.start).toBe(true);
  const transfer = items.find((i) => i.parts.length > 0)!;
  expect(transfer.labels.length).toBeGreaterThan(1);
  expect(transfer.labels[0].length).toBeGreaterThanOrEqual(transfer.labels.at(-1)!.length);
  expect(transfer.parts[0].texts).toHaveLength(3);
  expect(lanes[0].paint!.length).toBeGreaterThan(0);
});

test("a part's bits are given where its narrowest cell is as wide as the bit width the page gives, 9 px where it gives none", async ({ page }) => {
  await open(page);
  await bind(page, "a", SWD, WIRE);
  // The first read's parts, then far in on them, every part's bits: the narrowest cell of the first
  // part that has them, in ticks.
  const read = await ask<LaneAnswer[]>(page, "a", "window", READ);
  const first = read[0].items!.find((i) => i.parts.length > 0)!;
  const near: DecodeWindow = { start: first.start, end: first.end, width: 1200, bit: 0.01 };
  const close = await ask<LaneAnswer[]>(page, "a", "window", near);
  const part = close[0].items!.flatMap((i) => i.parts).find((p) => p.elements && p.elements.length > 1)!;
  const cell = Math.min(...part.elements!.map(([s, e]) => e - s));
  // The same part, its narrowest cell 8 px wide: no bits at the 9 px a digit's advance took, and
  // its bits at a digit's ink and a pixel, 7.5 px.
  const per = cell / 8;
  const at = (bit?: number): DecodeWindow => ({ start: part.start - 100 * per, end: part.start + 1100 * per, width: 1200, ...(bit === undefined ? {} : { bit }) });
  const bits = async (w: DecodeWindow) => {
    const lanes = await ask<LaneAnswer[]>(page, "a", "window", w);
    const same = lanes[0].items!.flatMap((i) => i.parts).find((p) => p.start === part.start && p.end === part.end);
    return same?.elements?.length ?? 0;
  };
  expect(await bits(at())).toBe(0);
  expect(await bits(at(8.5))).toBe(0);
  expect(await bits(at(7.5))).toBe(part.elements!.length);
});

test("the shelf's queries: an item selected, its analysis's list, and its text", async ({ page }) => {
  await open(page);
  await bind(page, "a", SWD, WIRE);
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", READ);
  const key = lanes[0].items!.find((i) => i.parts.length > 0)!.key;
  const selected = await ask<Selected>(page, "a", "select", 0, key);
  expect(selected.citation).toMatch(/^wire\/transfer\/\d+$/);
  expect(selected.cells.length).toBeGreaterThan(0);
  expect(selected.fields.length).toBeGreaterThan(0);
  expect(selected.reading).toBe(false);
  expect(await ask<Selected | null>(page, "a", "select", 0, { anchor: 1, kind: 0, disc: 0 } satisfies ItemKey)).toBeNull();
  const of: ListAsk = { analysis: 0, shows: { but: [] }, of: [READ.start, READ.end], near: { row: 0 }, seen: 10 };
  const listed = await ask<Listed>(page, "a", "listOn", of);
  expect(listed).toMatchObject({ state: "listed", whole: true });
  const list = await ask<ListPage>(page, "a", "list", listed.n, [0, 10]);
  expect(list.rows.length).toBeGreaterThan(0);
  for (const r of list.rows) expect(r.line).toContain(r.label);
  // Of one asked for in its place there is another part, and none of a number it never had.
  const lines = await ask<Listed>(page, "a", "listOn", { ...of, shows: { text: 0 } });
  expect(await ask<ListPage | null>(page, "a", "list", listed.n, [0, 10])).toBeNull();
  // No reference decoder declares a text.
  expect(await ask<TextPage>(page, "a", "text", lines.n, [0, 10], 0)).toMatchObject({ lines: [] });
  expect(await ask<TextPage | null>(page, "a", "text", lines.n + 1, [0, 10], 0)).toBeNull();
});

const REPO = new URL("../..", import.meta.url).pathname;

/** testdata's identify-swd as the CLI converts it with `flags`, as Save does. */
function converted(flags: string[]): Buffer {
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-saved-"));
  try {
    const out = join(dir, "saved.tickwave");
    const channels = ["--channel", "digital_3_0=SWCLK", "--channel", "digital_3_1=SWDIO"];
    execFileSync(join(REPO, "target/release/tickwave"), ["convert", "saleae", join(REPO, "testdata/saleae/identify-swd"), ...channels, ...flags, "-o", out], { stdio: ["ignore", "ignore", "pipe"] });
    return readFileSync(out);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Every item analysis 0 of recording `name` lists over its first `length` ticks, each `base` ticks
 * later on the axis. */
async function everyItem(page: Page, name: string, length: number, base: number) {
  const of: ListAsk = { analysis: 0, shows: { but: [] }, of: [0, length], near: { row: 0 }, seen: 10 };
  const listed = await ask<Listed>(page, name, "listOn", of);
  expect(listed).toMatchObject({ state: "listed", whole: true });
  const list = await ask<ListPage>(page, name, "list", listed.n, [0, 1_000_000]);
  return list.rows.map((r) => ({ key: r.key, kind: r.kind, label: r.label, condition: r.condition, start: r.start + base, end: r.end === null ? null : r.end + base }));
}

test("a shape reads the recording as the file Save writes with it: every item, its key, its label and its ticks but for where that file starts, over trims and moves together", async ({ page }) => {
  test.slow();
  await open(page);
  await bind(page, "shaped", "/fixtures/identify-swd.tickwave", WIRE);
  const LENGTH = 523_583_100;
  // Each kept span and move, as testdata/view/decode-moved.json's rows have them.
  const cases: { keep: Record<string, [number | null, number | null]>; by: Record<string, number>; base: number }[] = [
    { keep: { SWDIO: [null, 379_095_057] }, by: { SWCLK: 1000 }, base: 0 },
    { keep: { SWCLK: [377_094_057, null], SWDIO: [377_094_057, null] }, by: { SWCLK: 1000, SWDIO: 1000 }, base: 377_095_057 },
  ];
  const whole = await everyItem(page, "shaped", LENGTH, 0);
  for (const [k, { keep, by, base }] of cases.entries()) {
    const shape: Shape = ["SWCLK", "SWDIO"].flatMap((channel) => {
      const span = keep[channel];
      return span || by[channel] ? [{ channel, by: by[channel] ?? 0, keep: span ? ([span[0] ?? 0, span[1] ?? LENGTH] as const) : null }] : [];
    });
    await ask(page, "shaped", "setShape", shape);
    const got = await everyItem(page, "shaped", LENGTH + 1000, 0);
    const flags = [
      ...Object.entries(by).flatMap(([c, d]) => ["--offset", `${c}=${d}`]),
      ...Object.entries(keep).flatMap(([c, [a, b]]) => ["--keep", `${c}=${a ?? ""}..${b ?? ""}`]),
    ];
    const saved = converted(flags);
    await page.route(`**/saved-${k}.tickwave`, (r) => r.fulfill({ body: saved }));
    await bind(page, `saved-${k}`, `/saved-${k}.tickwave`, WIRE, [], {}, true);
    const want = await everyItem(page, `saved-${k}`, LENGTH + 1000 - base, base);
    expect(want.length).toBeGreaterThan(50);
    expect(got, flags.join(" ")).toEqual(want);
    expect(got, "as the whole recording").not.toEqual(whole);
  }
});

test("a reader's changes: a setting changed and set back, a decoder and a preset added, one removed, and one refused", async ({ page }) => {
  await open(page);
  const bound = await bind(page, "a", SWD, WIRE);
  await ask(page, "a", "window", READ);
  let a = await ask<Analyses>(page, "a", "change", { settings: { analysis: "wire", values: { turnaround: 2 } } });
  expect([a.analyses[0].held, a.tables[0].settings]).toEqual([false, { turnaround: 2 }]);
  expect(a.analyses[0].record).toContain("not used");
  expect((await ask<LaneAnswer[]>(page, "a", "window", READ))[0].items!.length).toBeGreaterThan(0);
  a = await ask<Analyses>(page, "a", "change", { settings: { analysis: "wire", values: { turnaround: 1 } } });
  expect(a.analyses[0].held).toBe(true);
  a = await ask<Analyses>(page, "a", "change", { add: [{ id: "adi", decoder: "adiv5", version: 1, label: null, inputs: { transfers: { analysis: "wire" } }, settings: {} }] });
  expect(a.analyses.map((x) => [x.id, x.reads])).toEqual([
    ["wire", null],
    ["adi", 0],
  ]);
  a = await ask<Analyses>(page, "a", "change", { remove: "wire" });
  expect(a.analyses).toEqual([]);
  expect(bound.analyses.presets).toContain("SWD, ADIv5, MEM-AP");
  a = await ask<Analyses>(page, "a", "change", { preset: "SWD, ADIv5, MEM-AP" });
  expect(a.analyses.map((x) => [x.id, x.reads])).toEqual([
    ["swd", null],
    ["adi", 0],
    ["mem", 1],
  ]);
  a = await ask<Analyses>(page, "a", "change", { add: [{ id: "bad", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "NOPE", SWDIO: "SWDIO" }, settings: {} }] });
  expect(a.refused).toMatch(/NOPE/);
  expect(await ask(page, "a", "change", { remove: "wire" })).toBeNull();
});

test("aliases of decoded items wait, then resolve current or missing, and say so as they change", async ({ page }) => {
  await open(page);
  await bind(page, "probe", SWD, WIRE);
  const lanes = await ask<LaneAnswer[]>(page, "probe", "window", READ);
  const cited = (await ask<Selected>(page, "probe", "select", 0, lanes[0].items![0].key)).citation;
  const bound = await bind(page, "a", SWD, WIRE, [alias(0, cited), alias(1, "wire/transfer/1")]);
  expect(bound.aliases.markers.map((m) => m.look)).toEqual(["pending", "pending"]);
  await expect.poll(async () => (await aliasesOf(page, "a", bound.aliases)).markers.map((m) => m.look)).toEqual(["current", "missing"]);
  expect((await aliasesOf(page, "a", bound.aliases)).lines.map(([c]) => c)).toEqual([cited, "wire/transfer/1"]);
});

test("an alias's derive at bind reads what its plan fetched, nothing of its own", async ({ page }) => {
  await open(page);
  await bind(page, "probe", LONG, WIRE);
  const lanes = await ask<LaneAnswer[]>(page, "probe", "window", MIDDLE);
  const cited = (await ask<Selected>(page, "probe", "select", 0, lanes[0].items![0].key)).citation;
  const { tag, src } = tagged(LONG);
  await bind(page, "a", src, WIRE, [alias(0, cited)]);
  await expect.poll(async () => (await ask<AliasState | null>(page, "a", "aliasState", "cited-0"))?.look).toBe("current");
  const fetched = await ask<Fetched>(page, "a", "fetched");
  expect(fetched.sync).toEqual({ requests: 0, bytes: 0 });
  // The tail and the magic, then the plan's blocks.
  expect(fetched.ahead.requests).toBeGreaterThan(2);
  expect((await log(tag)).length).toBe(fetched.ahead.requests);
});

test("the sessions of one recording share its bytes and blocks, and keep both when one closes, until the last does", async ({ page }) => {
  await open(page);
  const { tag, src } = tagged(LONG);
  await bind(page, "a", src, WIRE);
  await ask(page, "a", "window", MIDDLE);
  const read = (await log(tag)).length;
  const { decoded } = await ask<Fetched>(page, "a", "fetched");
  expect(decoded).toBeGreaterThan(0);
  await bind(page, "b", src, WIRE);
  expect((await ask<LaneAnswer[]>(page, "b", "window", MIDDLE))[0].items!.length).toBeGreaterThan(0);
  expect(await log(tag), "the second session read again what the first had").toHaveLength(read);
  expect((await ask<Fetched>(page, "b", "fetched")).decoded, "the second decoded again what the first had").toBe(decoded);
  await ask(page, "a", "close");
  // Elsewhere, it fetches into the bytes and the blocks the first left.
  const later = { ...MIDDLE, start: MIDDLE.start + 4_000_000, end: MIDDLE.end + 4_000_000 };
  expect((await ask<LaneAnswer[]>(page, "b", "window", later))[0].items!.length).toBeGreaterThan(0);
  const after = await ask<Fetched>(page, "b", "fetched");
  expect([after.sync.requests, after.decoded > decoded]).toEqual([0, true]);
  const more = (await log(tag)).length;
  expect(more).toBeGreaterThan(read);
  await ask(page, "b", "window", MIDDLE);
  expect(await log(tag), "the first window's bytes were let go").toHaveLength(more);
  // The last session to close lets the recording go: the next one opens it again.
  await ask(page, "b", "close");
  await bind(page, "c", src, WIRE);
  expect((await log(tag)).slice(more).map((r) => r.range).sort()).toEqual(["bytes=-32768", "bytes=0-7"]);
});

test("what is still asked of a session that closes is let go of as wanted no more, not as a failure", async ({ page }) => {
  await open(page);
  const { tag, src } = tagged("/fixtures/swd-long.tickwave");
  await bind(page, "a", `${src}&after=2&until=3&stall=5000`, WIRE);
  await expect.poll(async () => (await log(tag)).length).toBeGreaterThan(2);
  const outcome = await page.evaluate(() => {
    const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("a");
    const asked = d.cite("wire/transfer/24000000").then(() => "answered", (e: Error) => e.name);
    void d.close();
    return asked;
  });
  expect(outcome).toBe("AbortError");
});

test("a newer window supersedes one still fetching, and an abort stops one", async ({ page }) => {
  await open(page);
  // How many range reads binding makes, then sessions whose next read waits 5 s.
  const probe = tagged(LONG);
  await bind(page, "probe", probe.src, WIRE);
  const n = (await log(probe.tag)).length;
  const late = tagged(LONG);
  await bind(page, "a", `${late.src}&after=${n}&until=${n + 1}&stall=5000`, WIRE);
  // The second window goes once the first one's stalled read has reached the server: an aborted
  // request that never did would leave the stall to the second one's.
  const raced = await page.evaluate(
    async ([first, second, tag, n]) => {
      const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("a");
      const t0 = performance.now();
      const a = d.window(first).then(
        () => "answered",
        (e: Error) => e.name,
      );
      while ((await (await fetch(`/__log?tag=${tag}`)).json()).length <= n) await new Promise((r) => setTimeout(r, 10));
      const b = d.window(second).then(
        (l) => l[0].items!.length,
        (e: Error) => e.message,
      );
      return { first: await a, second: await b, ms: performance.now() - t0 };
    },
    [MIDDLE, { ...MIDDLE, start: MIDDLE.start + 50_000, end: MIDDLE.end + 50_000 }, late.tag, n] as const,
  );
  expect(raced.first).toBe("AbortError");
  expect(raced.second).toBeGreaterThan(0);
  expect(raced.ms).toBeLessThan(4000);

  const stalled = tagged(LONG);
  await bind(page, "b", `${stalled.src}&after=${n}&until=${n + 1}&stall=5000`, WIRE);
  const aborted = await page.evaluate(
    async ([w, tag, n]) => {
      const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("b");
      const stop = new AbortController();
      const t0 = performance.now();
      const asked = d.window(w, stop.signal).then(
        () => "answered",
        (e: Error) => e.name,
      );
      while ((await (await fetch(`/__log?tag=${tag}`)).json()).length <= n) await new Promise((r) => setTimeout(r, 10));
      stop.abort();
      return { asked: await asked, ms: performance.now() - t0 };
    },
    [MIDDLE, stalled.tag, n] as const,
  );
  expect(aborted.asked).toBe("AbortError");
  expect(aborted.ms).toBeLessThan(4000);
  const after = await ask<LaneAnswer[]>(page, "b", "window", MIDDLE);
  expect([after[0].deriving, after[0].provisional, after[0].items!.length > 0]).toEqual([false, false, true]);
});

test("of windows asked faster than they are answered, the newest is answered and most of those before it are let go, though the decode holds what each draws", async ({ page }) => {
  await open(page);
  await bind(page, "a", LONG, WIRE);
  await ask(page, "a", "window", MIDDLE);
  const said = await page.evaluate((w) => {
    const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("a");
    const asked = Array.from({ length: 40 }, (_, k) => d.window({ ...w, start: w.start + k * 100, end: w.end + k * 100 }));
    return Promise.all(asked.map((a) => a.then((l) => (l[0].items!.length > 0 ? "answered" : "empty"), (e: Error) => e.name)));
  }, MIDDLE);
  expect(said.at(-1)).toBe("answered");
  expect([...new Set(said)].sort()).toEqual(["AbortError", "answered"]);
  // The worker answers one of them wherever it hears of the next a little later.
  expect(said.filter((s) => s === "AbortError").length).toBeGreaterThan(20);
});

test("a server that ignores ranges sends the whole file once, and every read is served from it", async ({ page }) => {
  await open(page, `http://127.0.0.1:8125${PAGE}`);
  const { tag, src } = tagged(SWD);
  await bind(page, "a", src, WIRE);
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", READ);
  expect(lanes[0].items!.length).toBeGreaterThan(0);
  expect((await ask<Fetched>(page, "a", "fetched")).whole).toBe(true);
  const whole = (await log(tag)).filter((r) => r.status === 200);
  expect(whole.length).toBeGreaterThanOrEqual(1);
  expect(whole.length).toBeLessThanOrEqual(2);
});

/** What the worker told of reads that failed, and each time they were over. */
const told = async (page: Page) =>
  (await pushes(page)).flatMap((p) => (p.push === "failed" ? [`${p.name}: ${p.message}${p.again ? "" : ", for good"}`] : p.push === "recovered" ? ["recovered"] : []));

test("a read that fails or times out is told of and made again, what asked for it answered then", async ({ page }) => {
  await open(page);
  const probe = tagged(LONG);
  await bind(page, "probe", probe.src, WIRE);
  const n = (await log(probe.tag)).length;
  const flaky = tagged(LONG);
  await bind(page, "a", `${flaky.src}&after=${n}&until=${n + 1}&fail=503`, WIRE);
  expect((await ask<LaneAnswer[]>(page, "a", "window", MIDDLE))[0].items!.length).toBeGreaterThan(0);
  expect(await told(page)).toEqual(["TickwaveHttpError: swd-long.record.tickwave: HTTP 503", "recovered"]);
  const slow = tagged(LONG);
  await bind(page, "b", `${slow.src}&after=${n}&until=${n + 1}&stall=4000`, WIRE, [], { timeout: 2000 });
  const lanes = await ask<LaneAnswer[]>(page, "b", "window", MIDDLE);
  expect([lanes[0].deriving, lanes[0].items!.length > 0]).toEqual([false, true]);
  expect((await told(page)).slice(2)).toEqual([expect.stringMatching(/^TickwaveNetworkError: swd-long.record.tickwave: no answer/), "recovered"]);
});

test("a read whose answer stops part way, or whose connection closes there, is told of and made again", async ({ page }) => {
  await open(page);
  const probe = tagged(LONG);
  await bind(page, "probe", probe.src, WIRE);
  const n = (await log(probe.tag)).length;
  for (const [key, half] of [["stops", "half"], ["closes", "half=cut"]]) {
    const from = (await told(page)).length;
    await bind(page, key, `${tagged(LONG).src}&after=${n}&until=${n + 1}&${half}`, WIRE, [], { timeout: 2000 });
    const lanes = await ask<LaneAnswer[]>(page, key, "window", MIDDLE);
    expect([lanes[0].deriving, lanes[0].items!.length > 0], key).toEqual([false, true]);
    expect((await told(page)).slice(from), key).toEqual([expect.stringMatching(/^TickwaveNetworkError: swd-long.record.tickwave: the answer stopped/), "recovered"]);
  }
});

test("a bind whose reads fail opens its recording afresh until it can, and stops once it is let go", async ({ page }) => {
  await open(page);
  const flaky = tagged(LONG);
  // The open's first read fails; every one after it is answered.
  await bind(page, "a", `${flaky.src}&after=0&until=1&fail=503`, WIRE);
  expect(await told(page)).toEqual(["TickwaveHttpError: swd-long.record.tickwave: HTTP 503", "recovered"]);
  expect((await ask<LaneAnswer[]>(page, "a", "window", MIDDLE))[0].items!.length).toBeGreaterThan(0);
  const down = tagged(LONG);
  const let_go = await page.evaluate(
    async ([src, tables]) => {
      const { tickwaveDecode: hold } = window as unknown as { tickwaveDecode: Hold };
      const [n, stop] = [hold.pushes.length, new AbortController()];
      const bound = hold.bind("b", src, tables, [], { signal: stop.signal }).then(
        () => "bound",
        (e: Error) => e.name,
      );
      while (hold.pushes.length === n) await new Promise((r) => setTimeout(r, 10));
      stop.abort();
      return bound;
    },
    [`${down.src}&after=0&fail=503`, WIRE] as const,
  );
  expect(let_go).toBe("AbortError");
  const read = (await log(down.tag)).length;
  await page.waitForTimeout(3500);
  expect(await log(down.tag)).toHaveLength(read);
});

test("a change made while reads fail is answered at once, and its window once they are answered", async ({ page }) => {
  await open(page);
  const probe = tagged(LONG);
  await bind(page, "probe", probe.src, []);
  const { tag, src } = tagged(LONG);
  await bind(page, "a", `${src}&after=${(await log(probe.tag)).length}&fail=503`, []);
  await page.evaluate(
    ([text, window_]) => {
      const w = window as unknown as { tickwaveDecode: Hold; said: string[] };
      const d = w.tickwaveDecode.get("a");
      w.said = [];
      void d.window(window_).then((l) => {
        w.said.push(`window of ${l.length}`);
        void d.setRecipe(text).then((a) => w.said.push(`${a.analyses.length} analysis`));
        void d.window(window_).then((l) => w.said.push(`window of ${l.length}, ${l[0].items!.length > 0}`));
      });
    },
    ['[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }', MIDDLE] as const,
  );
  const said = () => page.evaluate(() => (window as unknown as { said: string[] }).said);
  await expect.poll(async () => (await told(page)).length).toBeGreaterThan(0);
  expect(await said()).toEqual(["window of 0", "1 analysis"]);
  await fetch(`http://127.0.0.1:8124/__up?tag=${tag}`);
  await expect.poll(said, { timeout: 10_000 }).toEqual(["window of 0", "1 analysis", "window of 1, true"]);
  await expect.poll(async () => (await told(page)).at(-1), { timeout: 10_000 }).toBe("recovered");
});

test("a bind aborted while its recording opens stops the open's reads, and the next bind opens it afresh", async ({ page }) => {
  await open(page);
  // The open's first two reads, its tail and its magic, wait 3 s.
  const { tag, src } = tagged(LONG);
  const slow = `${src}&after=0&until=2&stall=3000`;
  const aborted = await page.evaluate(
    async ([src, tables, tag]) => {
      const stop = new AbortController();
      const bound = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind("a", src, tables, [], { signal: stop.signal }).then(
        () => "bound",
        (e: Error) => e.name,
      );
      while ((await (await fetch(`/__log?tag=${tag}`)).json()).length < 2) await new Promise((r) => setTimeout(r, 50));
      stop.abort();
      return bound;
    },
    [slow, WIRE, tag] as const,
  );
  const at = Date.now();
  expect(aborted).toBe("AbortError");
  // Its own reads: a bind that waited for the aborted open would have taken that one's.
  await bind(page, "b", slow, WIRE);
  expect((await log(tag)).filter((r) => r.range === "bytes=-32768"), "the next bind took the aborted open").toHaveLength(2);
  // Once their wait is over, the stalled reads go unanswered: the browser stopped them.
  await page.waitForTimeout(Math.max(0, 3500 - (Date.now() - at)));
  expect((await log(tag)).slice(0, 2).map((r) => r.status)).toEqual([0, 0]);
});

/** How many items each analysis of recording `name` starts over [0, length), in `pieces` windows. */
async function counted(page: Page, name: string, length: number, pieces: number): Promise<number[]> {
  const counts: number[] = [];
  for (let p = 0; p < pieces; p++) {
    const [from, to] = [Math.floor((length * p) / pieces), Math.floor((length * (p + 1)) / pieces)];
    for (const lane of await ask<LaneAnswer[]>(page, name, "window", { start: from, end: to, width: 2000 })) {
      expect([lane.skipped, lane.provisional]).toEqual([false, false]);
      const n = lane.items ? lane.items.filter((i) => from <= i.start && i.start < to).length : 0;
      if (!lane.items) expect(lane.density!.rows).toEqual([]);
      counts[lane.analysis] = (counts[lane.analysis] ?? 0) + n;
    }
  }
  return counts;
}

/** The decoders' committed expected output's count of analysis `id`'s items in case `name`, each
 * decoder's in a file named by its versions too. */
function expected(name: string, id: string): number {
  const dir = "../crates/decoders/tests/expected";
  for (const f of readdirSync(dir)) {
    const text = readFileSync(`${dir}/${f}`, "utf8");
    const at = text.indexOf(`case ${name} analysis ${id}\n`);
    if (at >= 0) return Number(/\nitems (\d+)/.exec(text.slice(at))![1]);
  }
  throw new Error(`no expected output for ${name} ${id}`);
}

test("the decoders' synthetic JTAG and cJTAG recordings derive from their records what a pass decodes", async ({ page }) => {
  await open(page);
  // Their lengths, as `tickwave info` gives them.
  for (const [name, src, length] of [
    ["jtag-dap", JTAG, 641_200],
    ["cjtag", CJTAG, 359_400],
  ] as const) {
    const bound = await bind(page, name, src, recipe(name));
    expect(bound.analyses.analyses.every((a) => a.held)).toBe(true);
    const counts = await counted(page, name, length, 64);
    expect(counts).toEqual(bound.analyses.analyses.map((a) => expected(name, a.id)));
  }
});

test("a local file is read synchronously where nothing was fetched ahead: its pass, without a record, whose window is sent again once the pass passes it", async ({ page }) => {
  await open(page);
  const bound = await bind(page, "a", "/fixtures/swd-long.tickwave", WIRE, [], {}, true);
  expect(bound.analyses.record).toBeNull();
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", MIDDLE);
  expect(lanes[0].items!.length).toBeGreaterThan(0);
  await expect.poll(async () => (await pushes(page)).filter((p): p is Extract<DecodePush, { push: "progress" }> => p.push === "progress").at(-1)?.progress[0].finished).toBeGreaterThan(0);
  const fetched = await ask<Fetched>(page, "a", "fetched");
  expect(fetched.sync.requests).toBeGreaterThan(0);
  // Answered provisional while the pass was behind it, the window comes again once it isn't.
  const sent = (await pushes(page)).filter((p): p is Extract<DecodePush, { push: "window" }> => p.push === "window");
  const last = sent.at(-1)?.lanes ?? lanes;
  expect(last[0].provisional).toBe(false);
  expect(last[0].items!.length).toBe(lanes[0].items!.length);
});

test("a window asked ahead of the pass is pushed as its lanes are ready: SWD's and those stacked on it, while another decoder of the wire still derives, each lane once, then answered whole", async ({ page }) => {
  // End each worker slice after one host turn. Otherwise every lane can finish in 8 ms.
  await page.route("**/tickwave-decode-worker.js", async (route) => {
    const response = await route.fetch();
    const clock = "let elapsed = 0; performance.now = () => (elapsed += 10);";
    await route.fulfill({ response, body: clock + "\n" + (await response.text()) });
  });
  await open(page);
  const stack: Analysis[] = [
    ...WIRE,
    { id: "adi", decoder: "adiv5", version: 1, label: null, inputs: { transfers: { analysis: "wire" } }, settings: {} },
    { id: "mem", decoder: "mem-ap", version: 1, label: null, inputs: { accesses: { analysis: "adi" } }, settings: {} },
    ...WIRE.map((a) => ({ ...a, id: "other" })),
  ];
  await bind(page, "a", "/fixtures/swd-long.tickwave", stack);
  // 300 µs at 85 % of the capture, asked at once, while the pass is near its start.
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", { start: 40_800_000, end: 41_100_000, width: 1200 });
  expect(lanes.map((l) => l.deriving)).toEqual([false, false, false, false]);
  const sent = (await pushes(page)).filter((p): p is Extract<DecodePush, { push: "window" }> => p.push === "window" && p.lanes.length > 0);
  // Each push holds the lanes that took the window since the last, none still deriving it, until
  // every lane has; the pushes after the answer hold every lane.
  const [taking, seen] = [[] as (typeof sent)[number][], new Set<number>()];
  for (const p of sent) {
    if (seen.size === 4) break;
    taking.push(p);
    for (const l of p.lanes) seen.add(l.analysis);
  }
  const chains = taking.map((p) => p.lanes.map((l) => l.analysis)).sort((a, b) => a[0] - b[0]);
  expect(chains, "SWD and those stacked on it in one push, the other decoder in another").toEqual([[0, 1, 2], [3]]);
  expect(taking.flatMap((p) => p.lanes.map((l) => l.deriving))).toEqual([false, false, false, false]);
  expect(taking[0].lanes[0].items!.length).toBeGreaterThan(0);
});

test("on another site, the worker starts from a script of the page's own, and its module and the recording come from there", async ({ page }) => {
  await open(page, `${PAGE}?from=http://127.0.0.1:8126`);
  const { tag, src } = tagged(`http://127.0.0.1:8126${LONG}`);
  await bind(page, "a", src, WIRE);
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", MIDDLE);
  expect([lanes[0].deriving, lanes[0].provisional, lanes[0].items!.length > 0]).toEqual([false, false, true]);
  expect((await ask<Fetched>(page, "a", "fetched")).ahead.requests).toBeGreaterThan(2);
  expect((await log(tag)).every((r) => r.port === 8126)).toBe(true);
  const files = (await log("tickwave-decode")).filter((r) => r.port === 8126).map((r) => r.url);
  expect(files).toEqual(expect.arrayContaining(["/dist/tickwave-decode-worker.js", "/dist/tickwave-decode.wasm"]));
});

test("a page that decodes nothing loads neither the decode worker nor its module", async ({ page }) => {
  const { tag } = tagged("");
  await page.goto(`/e2e/pages/view.html?open&src=fixtures/identify-swd.bundle.tickwave&tag=${tag}`);
  await expect(page.locator("tickwave-view canvas").first()).toBeVisible();
  await page.waitForTimeout(500);
  const loaded = await page.evaluate(() => performance.getEntriesByType("resource").map((e) => e.name));
  expect(loaded.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
});

test("a window derived ahead of the pass finds a cited item but doesn't resolve its alias: the pass does, and its push gives the item's label", async ({ page }) => {
  await open(page);
  // swd-long without its record, SWD and its sessions: a stretch the pass hasn't reached as the
  // windows are asked, found as an inset's find finds it. The pass reads the file from its start and
  // waits at these bytes, which hold blocks before the stretch, until they're let through.
  const { tag, src } = tagged("/fixtures/swd-long.tickwave");
  const refuse = (ranges: string) => fetch(`http://127.0.0.1:8124/__refuse?tag=${tag}&ranges=${ranges}`);
  await refuse("100000-150000");
  const tables: Analysis[] = [
    ...WIRE,
    { id: "sessions", decoder: "swd-sessions", version: 1, label: null, inputs: { transfers: { analysis: "wire" } }, settings: {} },
  ];
  const cited = "sessions/stretch/23039953";
  const bound = await bind(page, "a", src, tables, [alias(1, cited)]);
  expect(bound.aliases.markers.map((m) => m.look)).toEqual(["pending"]);
  const last = async () => (await aliasesOf(page, "a", bound.aliases)).annotations[0];
  const shown = { start: 23_000_000, end: 23_100_000, width: 1200 };
  let c = await ask<{ selected: { start: number } | null; window: [number, number] | null }>(page, "a", "cite", cited, shown);
  const provisional: boolean[] = [];
  for (let round = 0; round < 3 && !c.selected && c.window; round++) {
    const lanes = await ask<LaneAnswer[]>(page, "a", "window", { start: c.window[0], end: c.window[1], width: 1200, drawn: false });
    provisional.push(lanes[1].provisional);
    c = await ask(page, "a", "cite", cited, shown);
  }
  expect(c.selected, "the stretch found").not.toBeNull();
  expect(provisional, "the windows asked for it").toEqual([true]);
  // An inset that found it there waits on the pass for its caption.
  expect((await last()).look, "the alias as pushed when the stretch was found").toBe("pending");
  await refuse("");
  await expect.poll(async () => (await last()).look, { timeout: 20_000 }).toBe("current");
  // As the pass gives it, from as the stretch closes, while its group, which its fuller label
  // reads, is still open.
  expect((await last()).annotation).toMatchObject({ label: expect.stringMatching(/^cited: A read-data period of 256 ns/), start: c.selected!.start });
});
