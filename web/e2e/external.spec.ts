// Decoders from WASM modules in the decode worker: tickwave's own from one draw what those built in
// do, and one that fails or runs on stops alone. The modules are built with
// `cargo test -p escapement-tickwave-external`, or as DECODING.md says.

import { test, expect, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import type { Analysis } from "../src/annotations.ts";
import type { DecodeWindow, LaneAnswer, ListAsk, Listed, ListPage } from "../src/decode/protocol.ts";
import type { Hold } from "./decode-harness.ts";

const SRC = "/fixtures/swd-long.tickwave";
const at = (name: string) => `../crates/external/decoders/${name}/target/wasm32-unknown-unknown/release/${name}.wasm`;
const MIDDLE: DecodeWindow = { start: 24_000_000, end: 24_100_000, width: 1200 };

test.skip(![SRC.slice(1), at("reference"), at("faults")].every((f) => existsSync(f)), "needs the modules, and swd-long from scripts/generate.ts");

const swd = (id: string, decoder: string): Analysis => ({ id, decoder, version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings: {} });
const adi = (id: string, decoder: string, of: string): Analysis => ({ id, decoder, version: 1, label: null, inputs: { transfers: { analysis: of } }, settings: {} });
const faulty = (id: string, fault: string): Analysis => ({ id, decoder: "test/faulty", version: 1, label: null, inputs: { line: "SWCLK" }, settings: { fault } });

async function open(page: Page): Promise<void> {
  await page.route("**/external/*.wasm", (r) => r.fulfill({ path: at(/(\w+)\.wasm$/.exec(r.request().url())![1]), contentType: "application/wasm" }));
  await page.goto("/e2e/pages/decode.html");
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
}

const bind = (page: Page, name: string, tables: Analysis[], modules: string[]) =>
  page.evaluate(
    ([name, src, tables, modules]) =>
      (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.bind(name, src, tables, [], {}, false, modules).then(
        () => "bound",
        (e: Error) => e.message,
      ),
    [name, SRC, tables, modules] as const,
  );

function ask<T>(page: Page, name: string, method: "window" | "listOn" | "list", ...args: unknown[]): Promise<T> {
  return page.evaluate(
    ([name, method, args]) => {
      const d = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get(name) as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>;
      return d[method](...args);
    },
    [name, method, args] as const,
  ) as Promise<T>;
}

test("decoders from a module draw and list what those built in do", async ({ page }) => {
  await open(page);
  expect(await bind(page, "ours", [swd("wire", "swd"), adi("adi", "adiv5", "wire")], [])).toBe("bound");
  expect(await bind(page, "theirs", [swd("wire", "ref/swd"), adi("adi", "ref/adiv5", "wire")], ["/external/reference.wasm"])).toBe("bound");
  // Once each pass is by the window: before that an answer says how far its own had come.
  const settled = async (name: string) => {
    await expect.poll(async () => (await ask<LaneAnswer[]>(page, name, "window", MIDDLE)).every((l) => !l.provisional)).toBe(true);
    return ask<LaneAnswer[]>(page, name, "window", MIDDLE);
  };
  const [ours, theirs] = [await settled("ours"), await settled("theirs")];
  expect(ours.map((l) => l.items?.length ?? 0).every((n) => n > 0)).toBe(true);
  expect(theirs).toEqual(ours);
  for (const analysis of [0, 1]) {
    const rows = async (name: string) => {
      const of: ListAsk = { analysis, shows: { but: [] }, of: [0, MIDDLE.end], near: { row: 0 }, seen: 10 };
      const { n } = await ask<Listed>(page, name, "listOn", of);
      return ask<ListPage>(page, name, "list", n, [0, 50]);
    };
    const [our, their] = [await rows("ours"), await rows("theirs")];
    expect(our.rows.length).toBeGreaterThan(0);
    expect(their).toEqual(our);
  }
});

test("a decoder that panics or never comes back stops alone, and the page hears why", async ({ page, browserName }) => {
  const said: string[] = [];
  page.on("console", (m) => void said.push(m.text()));
  await open(page);
  // Playwright's headless build of Chromium dies at any access outside a module's memory, where
  // Chromium throws. Its stack running out is one.
  const recurses = faulty("recurses", browserName === "chromium" ? "panic" : "recurse");
  const tables = [faulty("panics", "panic"), faulty("loops", "loop"), recurses, faulty("fine", "none"), swd("wire", "swd")];
  expect(await bind(page, "a", tables, ["/external/faults.wasm"])).toBe("bound");
  const start: DecodeWindow = { start: 0, end: 4_000, width: 1200 };
  const lanes = await ask<LaneAnswer[]>(page, "a", "window", start);
  expect(lanes[3].items!.length).toBeGreaterThan(0);
  expect(lanes[4].items!.length).toBeGreaterThan(0);
  await expect.poll(() => said.filter((s) => s.startsWith("tickwave: test/faulty failed:")).length, { timeout: 45_000 }).toBeGreaterThanOrEqual(3);
  expect(said.some((s) => s.includes("is one too many"))).toBe(true);
  expect(said.some((s) => s.includes("it ran for longer than a call may"))).toBe(true);
  await expect.poll(async () => (await ask<LaneAnswer[]>(page, "a", "window", { start: 2_000_000, end: 2_100_000, width: 1200 }))[1].stopped?.said ?? "").toContain("longer than a call may");
});

test("a file that's no module of decoders is refused by its reason", async ({ page }) => {
  await open(page);
  expect(await bind(page, "a", [swd("wire", "swd")], ["/fixtures/swd-long.tickwave"])).toContain("no module of WebAssembly");
  expect(await bind(page, "b", [swd("wire", "ref/none"), swd("ours", "swd")], ["/external/reference.wasm"])).toBe("bound");
  const left = await page.evaluate(() => (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode.get("b").bound.analyses.leftOut);
  expect(left).toEqual([expect.stringContaining("no decoder ref/none")]);
});
