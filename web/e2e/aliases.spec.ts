// Aliases of decoded items in a view, an inset, a reference and a chart's evidence, on
// e2e/pages/aliases.html: swd-long with a sidecar of an SWD `[[decode]]` table and three aliases
// bundled, with a decode record (swd-long-aliases.record.tickwave) and without
// (swd-long-aliases.bundle.tickwave), which scripts/generate.ts writes with the CLI. late-read
// cites the last transfer a turnaround of 2 doesn't decode; no-item and late-none cite no item, at
// the recording's start and a tick past late-read's anchor.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { squeezeFor } from "../src/render/fit.ts";
import { rowMiddle, unfold } from "./rows.ts";
import { details } from "./shelf.ts";

const PAGE = "/e2e/pages/aliases.html";
const RECORD = "fixtures/swd-long-aliases.record.tickwave";
const BUNDLE = "fixtures/swd-long-aliases.bundle.tickwave";
/** identify-swd with SWD and its sessions, a decode record of both, and an alias of a transfer of
 * the session, `member`. */
const SESSIONS = "fixtures/sessions.record.tickwave";
const CLI = "../target/release/tickwave";

test.skip(![RECORD, BUNDLE, CLI].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** late-read's item as the record gives it. */
const LATE = { start: 48_015_637, end: 48_027_114, label: "A late read: Read AP 0x0C: OK, 0x00000000" };
/** late-read's anchor, and late-none's. */
const LATE_ANCHOR = 48_015_758;
const LATE_NONE = 48_015_759;
/** late-read's item, cited without an alias, and a citation a tick past its anchor, which no
 * item holds. */
const CITED = `wire/transfer/${LATE_ANCHOR}`;
const NONE = `wire/transfer/${LATE_NONE}`;
/** The item's own label: late-read's, without the alias's. */
const ITEM = LATE.label.replace("A late read: ", "");
/** 60 µs around late-read. */
const AROUND = encodeURIComponent("47990000 48050000");
/** ink-2, which an alias's note takes, blue; the attention ink, a missing one's, red. */
const STYLE = encodeURIComponent("--ink-2: rgb(0, 0, 230); --attention-ink: rgb(230, 0, 0)");
const BLUE = [0, 0, 230];
const RED = [230, 0, 0];
/** The time axis, over the annotation lane. */
const AXIS = 24;
/** The first lane's labels, above its brackets. */
const LABELS = { top: AXIS + 4, height: 12 };

const tags = { n: 0 };
const tag = () => `aliases-${process.pid}-${Date.now()}-${tags.n++}`;

async function open(page: Page, query: string): Promise<void> {
  await page.goto(`${PAGE}?${query}`);
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
}

const settled = (e: Locator) => e.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const viewWindow = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const recipe = (view: Locator) => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe);
const setRecipe = (view: Locator, text: string) => view.evaluate((v, t) => void ((v as unknown as { recipe: string }).recipe = t), text);
const turnaround = (view: Locator) => view.evaluate((v) => (v as unknown as { decoders: { settings: Record<string, unknown>; from: string }[] }).decoders.map((d) => [d.settings.turnaround, d.from]));
const annotation = (inset: Locator) => inset.evaluate((i) => (i as unknown as { annotation: { id: string; start: number; end: number | null; label: string | null } | null }).annotation);
/** The recipe with SWD's turnaround set. */
const withTurnaround = (text: string, n: number) => text.replace("[decode.settings]", `[decode.settings]\nturnaround = ${n}`);

interface Band {
  /** Pixels near BLUE and near RED drawn whole, near BLUE at a pending alias's pale alpha, and
   * drawn at all. */
  blue: number;
  red: number;
  pale: number;
  inked: number;
  /** The CSS x of the leftmost pixel near BLUE drawn whole, or null. */
  blueLeft: number | null;
}

/** What the canvas draws in the annotation lane, over its first row, or in the plot's part of the
 * open decoder's row `row`. Counted in the page: a band's pixels are too many to send. */
async function band(view: Locator, row: "lane" | "errors" | { top: number; height: number }): Promise<Band> {
  const middle = typeof row === "string" ? await rowMiddle(view, row === "lane" ? null : row) : 0;
  return view.evaluate(
    (v, [row, colours, middle, axis]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const r = c.getBoundingClientRect();
      const s = c.width / r.width;
      const [top, height, left] =
        row === "lane"
          ? [axis, middle - 16 - axis, 0]
          : typeof row === "string"
            ? // A row's name sits in the names column, left of the plot.
              [middle - 11, 22, 234]
            : [row.top, row.height, 0];
      const x0 = Math.round(left * s);
      const d = c.getContext("2d")!.getImageData(x0, Math.round(top * s), c.width - x0, Math.max(1, Math.round(height * s))).data;
      const w = c.width - x0;
      const near = (i: number, rgb: number[]) => rgb.every((v, k) => Math.abs(d[i + k] - v) < 40);
      const out = { blue: 0, red: 0, pale: 0, inked: 0, blueLeft: null as number | null };
      for (let i = 0; i < d.length; i += 4) {
        const a = d[i + 3];
        if (a > 40) out.inked++;
        if (a > 200 && near(i, colours[0])) {
          out.blue++;
          const x = (x0 + ((i / 4) % w)) / s;
          if (out.blueLeft === null || x < out.blueLeft) out.blueLeft = x;
        }
        if (a > 200 && near(i, colours[1])) out.red++;
        if (a > 40 && a < 130 && near(i, colours[0])) out.pale++;
      }
      return out;
    },
    [row, [BLUE, RED], middle, AXIS] as const,
  );
}

/** The canvas x of tick `t`, from the view's own mapping (`tickAt`). */
async function xOf(view: Locator, t: number): Promise<number> {
  return view.evaluate((v, t) => {
    const r = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as { tickAt(x: number): number | null }).tickAt(r.x + x)!;
    const [a, b] = [r.width * 0.4, r.width * 0.6];
    const [ta, tb] = [at(a), at(b)];
    return a + ((t - ta) / (tb - ta)) * (b - a);
  }, t);
}

test.describe("a view", () => {
  test("at 390, an alias's label cut in the lane keeps its own words first, its item's figures after them", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.addInitScript(() => {
      const w = window as unknown as { drawn: Set<string> };
      w.drawn = new Set();
      const fill = CanvasRenderingContext2D.prototype.fillText;
      CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
        w.drawn.add(text);
        return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
      };
    });
    // late-read's anchor a little before the window's middle: room for about half its label.
    await open(page, `view&window=${AROUND}`);
    await settled(page.locator("#v"));
    const cut = () =>
      page.evaluate((whole) => [...(window as unknown as { drawn: Set<string> }).drawn].filter((t) => t.endsWith("…") && t.length > 1 && (whole.startsWith(t.slice(0, -1)) || t.startsWith("Read AP"))), LATE.label);
    await expect.poll(async () => (await cut()).length).toBeGreaterThan(0);
    expect(await cut()).toEqual([expect.stringMatching(/^A late read: /)]);
  });

  test("draws an alias at its anchor: current from the record, missing once a setting loses its item, current again set back", async ({ page }) => {
    await open(page, `view&window=${AROUND}&style=${STYLE}`);
    const view = page.locator("#v");
    await settled(view);
    // Current: its item's span bracketed from its start, its label from its anchor, in ink-2, as
    // the lane's other notes. late-none, a tick past its anchor, is missing throughout, in the
    // attention ink.
    const current = await band(view, "lane");
    expect(current.blue).toBeGreaterThan(20);
    expect(Math.abs(current.blueLeft! - (await xOf(view, LATE.start)))).toBeLessThan(3);
    expect(Math.abs((await band(view, LABELS)).blueLeft! - ((await xOf(view, LATE_ANCHOR)) + 4))).toBeLessThan(3);
    const red = current.red;
    expect(red).toBeGreaterThan(0);
    await unfold(view, "SWD");
    expect((await band(view, "errors")).inked).toBe(0);
    const text = (await recipe(view))!;
    expect(text).toContain('id = "wire"');
    // A turnaround of 2 decodes the window again, with faults, and loses the cited transfer.
    await setRecipe(view, withTurnaround(text, 2));
    await expect.poll(() => turnaround(view)).toEqual([[2, "pass"]]);
    await expect.poll(async () => (await band(view, "errors")).inked).toBeGreaterThan(0);
    await expect
      .poll(async () => {
        // The pass reaches late-read near the recording's end.
        const b = await band(view, "lane");
        return [b.blue, b.red > red];
      }, { timeout: 30_000 })
      .toEqual([0, true]);
    // Set back: the record's again, current, the window as it was.
    await setRecipe(view, text);
    await expect.poll(() => turnaround(view)).toEqual([[1, "record"]]);
    await expect
      .poll(async () => {
        const b = await band(view, "lane");
        return [b.blue > 20, b.red];
      })
      .toEqual([true, red]);
    await expect.poll(async () => (await band(view, "errors")).inked).toBe(0);
  });

  test("draws an alias pale while the pass is behind it, then current", async ({ page }) => {
    // The first 60 reads wait 80 ms each: the pass reaches late-read seconds after the window
    // ahead of it has decoded.
    await open(page, `view&src=${BUNDLE}&window=${AROUND}&style=${STYLE}&tag=${tag()}&after=0&until=60&stall=80`);
    const view = page.locator("#v");
    await settled(view);
    // The steps' count, a live region, is set only when its words change.
    await view.evaluate((v) => {
      const w = window as unknown as { said: number };
      w.said = 0;
      new MutationObserver((m) => (w.said += m.length)).observe(v.shadowRoot!.querySelector(".steps .count")!, { childList: true, characterData: true, subtree: true });
    });
    // late-read and late-none both wait, pale.
    const pending = await band(view, "lane");
    expect([pending.pale > 10, pending.blue, pending.red]).toEqual([true, 0, 0]);
    await expect.poll(async () => (await band(view, "lane")).blue, { timeout: 30_000 }).toBeGreaterThan(20);
    expect(await page.evaluate(() => (window as unknown as { said: number }).said)).toBe(0);
  });

  test("steps through aliases with the annotations, and window= and show() bring one into view", async ({ page }) => {
    await open(page, `view&window=late-read`);
    const view = page.locator("#v");
    await settled(view);
    // Opened while the pass was behind it, at its anchor, which its item holds.
    let w = await viewWindow(view);
    expect(w.start < LATE.start && w.end > LATE.end).toBe(true);
    // In start order: no-item at the recording's start, late-read, late-none past its anchor.
    const count = view.locator(".steps .count");
    await expect(count).toHaveText("2 of 3");
    await view.locator(".steps .next").click();
    await expect(count).toHaveText("3 of 3");
    await expect.poll(async () => ((w = await viewWindow(view)), w.start < LATE_NONE && w.end > LATE_NONE)).toBe(true);
    await view.locator(".steps .prev").click();
    await view.locator(".steps .prev").click();
    await expect(count).toHaveText("1 of 3");
    await expect.poll(async () => ((w = await viewWindow(view)), w.start < 1 && w.end > 1)).toBe(true);
    // Current, its item's span with a quarter of it either side.
    await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("late-read"));
    w = await viewWindow(view);
    expect([w.start, w.end].map(Math.round)).toEqual([LATE.start - (LATE.end - LATE.start) / 4, LATE.end + (LATE.end - LATE.start) / 4].map(Math.round));
    await expect(count).toHaveText("2 of 3");
  });
});

test("settled waits for an alias the decode record is still deriving", async ({ page }) => {
  // The view shows the recording's start, whose chain reads the first blocks alone. The record's
  // chain derives the cited read and late-none from blocks past the first half, each held 50 ms, so it
  // outlasts everything else settled() waits for.
  const half = statSync(RECORD).size / 2;
  let held = 0;
  await page.route("**/swd-long-aliases.record.tickwave*", async (route) => {
    const from = Number(/^bytes=(\d+)-/.exec(route.request().headers()["range"] ?? "")?.[1] ?? 0);
    if (from > half) {
      held++;
      await new Promise((r) => setTimeout(r, 50));
    }
    await route.continue();
  });
  await open(page, `view&window=${encodeURIComponent("0 60000")}&ref=${CITED}&inset=late-none`);
  const [view, ref, inset] = [page.locator("#v"), page.locator("#r"), page.locator("#i0")];
  // Read in the task settled() resolves in: the view describes a reference by its item's label.
  const described = await view.evaluate(async (v) => {
    await (v as unknown as { settled(): Promise<void> }).settled();
    return document.getElementById("r")!.getAttribute("aria-description");
  });
  await expect(ref).toHaveAttribute("aria-description", ITEM);
  expect(described).toBe(ITEM);
  expect(held, "blocks held").toBeGreaterThan(20);
  await settled(inset);
  expect(await inset.evaluate((i) => i.shadowRoot!.querySelector(".decoded-note")!.textContent)).toMatch(/^missing, /);
});

test("settled waits for a reference to be told of the item it cites", async ({ page }) => {
  // Each answer to where an alias stands comes 200 ms late, long after the view has drawn the rest.
  await page.addInitScript(() => {
    const Real = window.Worker;
    window.Worker = class extends Real {
      #asked = new Set<number>();
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", (e: MessageEvent<{ id?: number }>) => {
          if (!this.#asked.delete(e.data.id ?? -1)) return;
          e.stopImmediatePropagation();
          setTimeout(() => this.dispatchEvent(new MessageEvent("message", { data: e.data })), 200);
        });
      }
      override postMessage(m: { id: number; op: string }, transfer?: StructuredSerializeOptions | Transferable[]): void {
        if (m.op === "aliasState") this.#asked.add(m.id);
        super.postMessage(m, transfer as Transferable[]);
      }
    };
  });
  await open(page, `view&window=${AROUND}&ref=${CITED}`);
  const described = await page.locator("#v").evaluate(async (v) => {
    await (v as unknown as { settled(): Promise<void> }).settled();
    return document.getElementById("r")!.getAttribute("aria-description");
  });
  expect(described).toBe(ITEM);
});

test.describe("an inset", () => {
  test("decodes its alias on the recording's own settings, whatever a view of it takes", async ({ page }) => {
    await open(page, `view&window=${AROUND}&style=${STYLE}&inset=late-read`);
    const [view, inset] = [page.locator("#v"), page.locator("#i0")];
    await settled(view);
    await settled(inset);
    await setRecipe(view, withTurnaround((await recipe(view))!, 2));
    await expect.poll(async () => (await band(view, "lane")).blue).toBe(0);
    await settled(inset);
    expect(await annotation(inset)).toMatchObject({ id: "late-read", start: LATE.start, end: LATE.end, label: LATE.label });
    await expect(inset.locator("figcaption")).toHaveText("A late read");
    await expect(inset.locator(".decoded-note")).toBeHidden();
  });

  test("keeps one height from its first frame, current, provisional, pending or missing", async ({ page }) => {
    // Each frame's height from the first drawn; and before it, whether the caption or the foot
    // showed, growing the inset towards a height it then changes.
    await page.addInitScript(() => {
      const w = window as unknown as { heights: number[]; early: boolean };
      [w.heights, w.early] = [[], false];
      const watch = () => {
        const i = document.querySelector<HTMLElement>("#i0");
        const r = i?.shadowRoot;
        if (r?.querySelector("canvas")?.style.height) {
          if (w.heights[w.heights.length - 1] !== i!.offsetHeight) w.heights.push(i!.offsetHeight);
        } else if (r && [...r.querySelectorAll<HTMLElement>("figcaption, .foot")].some((e) => e.offsetHeight > 0)) w.early = true;
        requestAnimationFrame(watch);
      };
      requestAnimationFrame(watch);
    });
    const heights = () => page.evaluate(() => (window as unknown as { heights: number[] }).heights);
    const early = () => page.evaluate(() => (window as unknown as { early: boolean }).early);
    const note = (inset: Locator) => inset.evaluate((i) => {
      const n = i.shadowRoot!.querySelector<HTMLElement>(".decoded-note")!;
      return n.hidden ? null : n.textContent;
    });
    const seen: number[] = [];
    // Current from the record, and missing.
    for (const id of ["late-read", "no-item"]) {
      await open(page, `inset=${id}`);
      const inset = page.locator("#i0");
      await settled(inset);
      expect(await note(inset), id).toEqual(id === "late-read" ? null : expect.stringMatching(/^missing, /));
      expect(await early(), id).toBe(false);
      seen.push(...(await heights()));
    }
    // Without the record, the pass held back: late-read provisional from the window ahead, then
    // current; late-none pending, then missing.
    for (const id of ["late-read", "late-none"]) {
      await open(page, `src=${BUNDLE}&inset=${id}&tag=${tag()}&after=0&until=60&stall=80`);
      const inset = page.locator("#i0");
      await settled(inset);
      if (id === "late-read") {
        expect(await note(inset)).toBeNull();
        expect(await annotation(inset)).toMatchObject({ start: LATE.start, end: LATE.end });
      } else expect(await note(inset)).toMatch(/^pending, /);
      await expect.poll(() => note(inset), { timeout: 30_000 }).toEqual(id === "late-read" ? null : expect.stringMatching(/^missing, /));
      await expect.poll(async () => (await annotation(inset))?.label, { timeout: 30_000 }).toBe(id === "late-read" ? LATE.label : "No item late");
      expect(await early(), id).toBe(false);
      seen.push(...(await heights()));
    }
    expect(new Set(seen).size, String(seen)).toBe(1);
  });

  test("in a closed details loads nothing of decoding until it opens", async ({ page }) => {
    await open(page, `details=late-read`);
    const decoding = () => page.evaluate(() => performance.getEntriesByType("resource").some((e) => e.name.endsWith("/dist/tickwave-decode-worker.js")));
    await page.waitForTimeout(500);
    expect(await decoding()).toBe(false);
    await page.locator("#d summary").click();
    const inset = page.locator("#d0");
    await expect(inset.locator("figcaption")).toHaveText("A late read");
    await settled(inset);
    expect(await annotation(inset)).toMatchObject({ label: LATE.label });
    expect(await decoding()).toBe(true);
  });
});

test("a view and an alias's inset of one recording decode over the viewer's read of its end, read once, the inset without ladders", async ({ page }) => {
  // The decode worker's binds, as the page sends them.
  await page.addInitScript(() => {
    const binds: { ladders?: boolean; tail: boolean }[] = [];
    (window as unknown as { e2eBinds: typeof binds }).e2eBinds = binds;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const msg = m as { op?: string; tables?: unknown; ladders?: boolean; tail?: unknown };
      if (msg?.op === "bind" && msg.tables) binds.push({ ladders: msg.ladders, tail: msg.tail !== undefined });
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    };
  });
  const t = tag();
  await open(page, `view&window=${AROUND}&inset=late-read&tag=${t}`);
  await settled(page.locator("#v"));
  await settled(page.locator("#i0"));
  const binds = await page.evaluate(() => (window as unknown as { e2eBinds: { ladders?: boolean; tail: boolean }[] }).e2eBinds);
  expect(binds).toEqual(expect.arrayContaining([{ tail: true }, { ladders: false, tail: true }]));
  expect(binds).toHaveLength(2);
  const ranges = ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${t}`)).json()) as { range: string | null }[]).map((r) => r.range);
  expect(ranges.filter((r) => r === "bytes=-32768"), "the file's end, read again").toHaveLength(1);
  expect(ranges.filter((r) => r === "bytes=0-7"), "the magic, read again").toHaveLength(1);
  // The view's alias and the inset's derive from the record's checkpoints at once: the second
  // waits for the first's fetches. A range is read by the viewer and by the decode worker.
  const most = Math.max(...[...new Set(ranges)].map((r) => ranges.filter((x) => x === r).length));
  expect(most, "a range fetched by both sessions").toBeLessThanOrEqual(2);
});

test("a view of a recording its first read holds whole decodes it with no read of its own", async ({ page }) => {
  const t = tag();
  await open(page, `view&src=fixtures/decoding.record.tickwave&tag=${t}`);
  await settled(page.locator("#v"));
  const log = (await (await fetch(`http://127.0.0.1:8124/__log?tag=${t}`)).json()) as { url: string; range: string | null }[];
  // The viewer's: its read of the end, which the server refuses with the file's size, then the
  // whole file. The decode worker takes that and reads nothing.
  const last = statSync("fixtures/decoding.record.tickwave").size - 1;
  expect(log.filter((r) => r.url.startsWith("/fixtures/")).map((r) => r.range)).toEqual(["bytes=-32768", `bytes=0-${last}`]);
});

test("an alias's inset draws the track of the analysis it cites, its name plain", async ({ page }) => {
  // The capture's first read as SWD's transfer and as ADIv5's access, which reads that transfer.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/identify-swd.tickwave"], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    "",
    '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }',
    "",
    '[[annotation]]\nid = "transfer"\nref = "wire/transfer/377095057"\nlabel = "The transfer"',
    "",
    '[[annotation]]\nid = "access"\nref = "adi/dp-read/377095057"\nlabel = "The access"',
  ].join("\n");
  await page.route("**/fixtures/c5-adi.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const shown: { label: string | null; height: string }[] = [];
  for (const cited of ["transfer", "access"]) {
    await page.goto(`/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c5-adi.annotations.toml&annotation=${cited}`);
    const inset = page.locator("#i");
    await settled(inset);
    shown.push({ label: (await annotation(inset))?.label ?? null, height: await inset.evaluate((i) => i.shadowRoot!.querySelector("canvas")!.style.height) });
    // Its decoded tracks' names stay plain text: no dialog, grip or ⋯ in an inset.
    await expect(inset.locator(".track-name, dialog")).toHaveCount(0);
  }
  expect(shown.map((s) => s.label)).toEqual(["The transfer: Read DP 0x00: OK, 0x6BA02477", "The access: DP read DPIDR 0x6BA02477"]);
  // SWD's track and ADIv5's lay out their own rows.
  expect(shown[0].height).not.toBe(shown[1].height);
});

test("an alias's inset lays out only the rows and lanes its span holds, and keeps them as it zooms", async ({ page }) => {
  // identify-swd's SWD and its sessions: a write's request, as a reference's popover shows it on
  // Escapement's pages; the write; a transfer of the session, as an inset there shows it; one at
  // 100 ms, where nothing is decoded; and a plain span, which draws no track.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/identify-swd.tickwave"], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    '[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\nlabel = "SWD"\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    "",
    '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "swd" } }',
    "",
    '[[annotation]]\nid = "request"\nref = "swd/request/377230978"\nlabel = "The write\'s request"',
    "",
    '[[annotation]]\nid = "write"\nref = "swd/transfer/377230978"\nlabel = "The write"',
    "",
    '[[annotation]]\nid = "member"\nref = "sessions/transfer/377278181"\nlabel = "A transfer of the session"',
    "",
    '[[annotation]]\nid = "none"\nref = "swd/transfer/100000000"\nlabel = "Nothing"',
    "",
    '[[annotation]]\nid = "plain"\nstart = "200 ms"\nend = "201 ms"\nchannels = ["SWCLK", "SWDIO"]\nlabel = "A plain span"',
  ].join("\n");
  await page.route("**/fixtures/c11-rows.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const height = (e: Locator) => e.evaluate((i) => parseFloat(i.shadowRoot!.querySelector("canvas")!.style.height));
  const heights: Record<string, number> = {};
  for (const cited of ["plain", "request", "write", "member", "none"]) {
    await page.goto(`/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c11-rows.annotations.toml&annotation=${cited}`);
    const inset = page.locator("#i");
    await settled(inset);
    heights[cited] = await height(inset);
  }
  // The reference's popover holds an inset of the request.
  await open(page, "");
  await page.evaluate(() => {
    const r = document.createElement("tickwave-ref");
    r.id = "r";
    r.setAttribute("src", "../../fixtures/identify-swd.tickwave");
    r.setAttribute("annotations", "../../fixtures/c11-rows.annotations.toml");
    r.setAttribute("annotation", "request");
    r.textContent = "the request";
    document.body.append(r);
  });
  await page.locator("#r").hover();
  const popped = page.locator("#r").locator("tickwave-inset");
  await expect(popped).toBeVisible();
  await settled(popped);
  heights.popover = await height(popped);
  // Under the same channels as the plain span: a 4 px gap, then the track's lanes, 24 px each.
  const lanes = Object.fromEntries(["request", "popover", "write", "member", "none"].map((a) => [a, (heights[a] - heights.plain - 4) / 24]));
  expect(lanes, JSON.stringify(heights)).toEqual({
    // Transfers and parts, then the parts row: no "after ack", no "errors".
    request: 3,
    popover: 3,
    // The write's acknowledge check too.
    write: 4,
    // The session, two of the groups' three lanes and the transfer: no third groups lane, no
    // "data", and the sessions draw no parts row.
    member: 4,
    // Nothing decoded there: the first row, for the note saying why, and the parts row.
    none: 2,
  });
  // Each item drawn on that layout: the session's transfer in the track's last lane, where the
  // full layout has the groups' third. The inset draws no axis, so the track ends 4 px above the
  // canvas's foot.
  await page.goto("/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c11-rows.annotations.toml&annotation=member");
  const member = page.locator("#i");
  await settled(member);
  const inked = await member.evaluate((i) => {
    const c = i.shadowRoot!.querySelector("canvas")!;
    const s = c.width / c.getBoundingClientRect().width;
    const [x0, top] = [Math.round(c.width * 0.5), c.height - Math.round(28 * s)];
    const d = c.getContext("2d")!.getImageData(x0, top, c.width - x0, Math.round(24 * s)).data;
    let n = 0;
    for (let k = 3; k < d.length; k += 4) if (d[k] > 100) n++;
    return n;
  });
  expect(inked, "the transfer's box in the last lane").toBeGreaterThan(0);
  // Zoomed in on its request, where nothing is on the acknowledge check's row, the write's inset
  // keeps its rows.
  await page.goto("/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c11-rows.annotations.toml&annotation=write");
  const inset = page.locator("#i");
  await settled(inset);
  const b = (await inset.locator("canvas").boundingBox())!;
  await page.mouse.move(b.x + b.width * 0.15, b.y + 40);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -900);
  await page.keyboard.up("Control");
  // The request is its first 8 µs, its acknowledge's turnaround after it.
  await expect.poll(() => inset.evaluate((i) => (i as unknown as { zoomed: { end: number } | null }).zoomed?.end ?? Infinity)).toBeLessThan(377_230_978 + 8000);
  await settled(inset);
  expect(await height(inset)).toBe(heights.write);
});

test("an alias's inset whose span the decode skips keeps every row", async ({ page }) => {
  // late-read's inset over the record lays out from its span: transfers, parts and after ack, and
  // the parts row. Without the record, with the pass held back and 5 ms either side, its span is
  // more than a window derives ahead of the pass (present's AHEAD_AT_MOST, 10 ms, after widening),
  // so the decode skips it and its answer says nothing of the items there: the track keeps its
  // every row, errors and WAIT runs too.
  const height = (e: Locator) => e.evaluate((i) => parseFloat(i.shadowRoot!.querySelector("canvas")!.style.height));
  await page.goto(`/e2e/pages/inset.html?src=${RECORD}&annotation=late-read`);
  const laid = page.locator("#i");
  await settled(laid);
  const fitted = await height(laid);
  await page.goto(`/e2e/pages/inset.html?src=${BUNDLE}&annotation=late-read&pad=5%20ms&tag=${tag()}&after=0&until=60&stall=80`);
  const skipped = page.locator("#i");
  await expect.poll(() => skipped.evaluate((i) => i.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 30_000 }).not.toBe("");
  expect((await height(skipped)) - fitted, "the errors and WAIT runs rows too").toBe(2 * 24);
});

test("no name in an inset's names column is squeezed past its share of its width, down to a 100 px page", async ({ page }) => {
  // Each text drawn with a maxWidth, checked against its own width in its own font: a name squeezed
  // further is cut or left off (fitName). The sessions' inset holds a track's name and its rows';
  // energy's a channel's, under_range, that a narrow column can't hold.
  test.skip(!existsSync(SESSIONS), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");
  await page.addInitScript(() => {
    const drawn: [string, number, string][] = [];
    (window as unknown as { drawn: typeof drawn }).drawn = drawn;
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (text: string, x: number, y: number, maxWidth?: number) {
      if (maxWidth === undefined) return fill.call(this, text, x, y);
      drawn.push([text, maxWidth, this.font]);
      return fill.call(this, text, x, y, maxWidth);
    };
  });
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/energy.tickwave"], { encoding: "utf8" }))![0];
  const sidecar = `format = "tickwave-annotations/1.1"\nrecording_id = "${id}"\n\n[[annotation]]\nid = "over"\nstart = "10 ms"\nend = "11 ms"\nchannels = ["under_range"]\nlabel = "Over"\n`;
  await page.route("**/fixtures/energy-over.annotations.toml", (r) => r.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const pages = [
    { url: `/e2e/pages/inset.html?src=${SESSIONS}&annotation=member`, wide: ["SWCLK", "SWDIO", "sessions"] },
    { url: "/e2e/pages/inset.html?src=fixtures/energy.tickwave&annotations=fixtures/energy-over.annotations.toml&annotation=over", wide: ["under_range"] },
  ];
  for (const { url, wide } of pages) {
    for (const width of [100, 160, 288]) {
      await page.setViewportSize({ width, height: 600 });
      await page.goto(url);
      await settled(page.locator("#i"));
      // Each name drawn, its room, and its own width in its font.
      const drawn = await page.evaluate(() => {
        const ctx = document.createElement("canvas").getContext("2d")!;
        return (window as unknown as { drawn: [string, number, string][] }).drawn.map(([text, room, font]) => {
          ctx.font = font;
          return [text, room, ctx.measureText(text).width] as const;
        });
      });
      const names = drawn.map(([text]) => text);
      const squeezed = drawn.flatMap(([text, room, w]) => (room < squeezeFor(text) * w - 0.5 ? [`${text} in ${room.toFixed(1)} px`] : []));
      expect(squeezed, `${url} at ${width} px`).toEqual([]);
      if (width === 288) expect(names, `${url}: the names drawn whole`).toEqual(expect.arrayContaining(wide));
    }
  }
});

test("an alias's inset whose decode fails to load says so, and lays out its rows", async ({ page }) => {
  await page.route("**/dist/tickwave-decode.wasm", (route) => route.fulfill({ status: 404, body: "" }));
  await open(page, `inset=late-read`);
  const inset = page.locator("#i0");
  await expect(inset.locator('[part="notice"]')).toBeVisible();
  await expect(inset.locator("figcaption")).toHaveText("A late read");
  await expect.poll(() => inset.evaluate((i) => i.shadowRoot!.querySelector("canvas")!.style.height)).not.toBe("");
});

test.describe("a reference", () => {
  /** Opens #r as the focus arriving on it does. */
  async function openByKeys(page: Page): Promise<Locator> {
    const ref = page.locator("#r");
    await ref.evaluate((r) => (r as HTMLElement).focus());
    await expect(ref.locator('[part="popover"]')).toBeVisible();
    return ref;
  }
  /** Where the control is: on the page, and in the popover. */
  const control = (ref: Locator) =>
    ref.evaluate((r) => {
      const b = r.shadowRoot!.querySelector(".differs button")!.getBoundingClientRect();
      const p = r.shadowRoot!.querySelector(".pop")!.getBoundingClientRect();
      return { page: [b.x + scrollX, b.y + scrollY, b.width, b.height], popover: [b.x - p.x, b.y - p.y] };
    });
  const focused = (ref: Locator) => ref.evaluate((r) => r.shadowRoot!.activeElement?.closest("button")?.querySelector(".held > span:not(.widest)")?.textContent ?? null);

  test("opens with no line where the view's settings are the recording's", async ({ page }) => {
    await open(page, `view&window=${AROUND}&ref=late-read`);
    await settled(page.locator("#v"));
    const ref = await openByKeys(page);
    await settled(ref.locator("tickwave-inset"));
    await expect(ref.locator('[part="differs"]')).toHaveCount(0);
  });

  test("where they differ, opens with the line, whose control switches the view's chain, fires tickwave-recipe and holds its place", async ({ page }) => {
    await open(page, `view&window=${AROUND}&ref=late-read`);
    const view = page.locator("#v");
    await settled(view);
    await page.evaluate(() => {
      const w = window as unknown as { recipes: string[] };
      w.recipes = [];
      document.addEventListener("tickwave-recipe", (e) => w.recipes.push((e as CustomEvent<{ recipe: string }>).detail.recipe));
    });
    const recipes = () => page.evaluate(() => (window as unknown as { recipes: string[] }).recipes);
    const text = (await recipe(view))!;
    await setRecipe(view, withTurnaround(text, 2));
    await expect.poll(() => turnaround(view)).toEqual([[2, "pass"]]);
    // The page's own change is no reader's: it fires nothing.
    expect(await recipes()).toEqual([]);
    const ref = await openByKeys(page);
    const line = ref.locator('[part="differs"]');
    await expect(line).toHaveAttribute("aria-live", "polite");
    // The state keeps two lines' room, whatever it says.
    const room = await line.locator(".state").evaluate((e) => [e.getBoundingClientRect().height, parseFloat(getComputedStyle(e).lineHeight)]);
    expect(room[0]).toBeCloseTo(2 * room[1], 0);
    await expect.poll(() => line.locator(".state").textContent()).toMatch(/^In the view: missing, /);
    const words = line.locator("button .held > span:not(.widest)");
    await expect(words).toHaveText("Use the recording's settings");
    await settled(ref.locator("tickwave-inset"));
    // The control is next in the focus order.
    await page.keyboard.press("Tab");
    expect(await focused(ref)).toBe("Use the recording's settings");
    const before = await control(ref);
    await page.keyboard.press("Enter");
    await expect.poll(() => turnaround(view)).toEqual([[1, "record"]]);
    await expect(words).toHaveText("Use my settings");
    await expect.poll(() => line.locator(".state").textContent()).toBe(`In the view: current: ${LATE.label}`);
    expect(await control(ref)).toEqual(before);
    expect(await focused(ref)).toBe("Use my settings");
    expect((await recipes()).map((r) => r.includes("turnaround"))).toEqual([false]);
    await page.keyboard.press("Enter");
    await expect.poll(() => turnaround(view)).toEqual([[2, "pass"]]);
    await expect(words).toHaveText("Use the recording's settings");
    expect(await control(ref)).toEqual(before);
    expect((await recipes()).map((r) => r.includes("turnaround = 2"))).toEqual([false, true]);
    await page.keyboard.press("Escape");
    await expect(ref.locator('[part="popover"]')).toBeHidden();
  });

  test("to an alias in a closed view shows the recording's own decode of it, with no line", async ({ page }) => {
    await open(page, `view=closed&ref=late-read`);
    const ref = await openByKeys(page);
    const inset = ref.locator("tickwave-inset");
    await expect(inset.locator("figcaption")).toHaveText("A late read");
    await settled(inset);
    expect(await annotation(inset)).toMatchObject({ label: LATE.label });
    await expect(ref.locator('[part="differs"]')).toHaveCount(0);
    await expect(page.locator("#v")).not.toHaveAttribute("open");
  });
});

test("a chart's point citing an alias opens its inset, which loads decoding as it first shows", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/e2e/pages/evidence.html");
  const chart = page.locator("#c");
  await chart.evaluate((c) => (c as unknown as { settled(): Promise<void> }).settled());
  await chart.evaluate(async (c, src) => {
    const data = await (await fetch("/fixtures/evidence.chart.json")).json();
    data.series[0].points[0].evidence = { recording: src, annotation: "late-read" };
    (c as HTMLElement & { data: unknown }).data = data;
  }, `/${RECORD}`);
  const decoding = () => page.evaluate(() => performance.getEntriesByType("resource").some((e) => e.name.endsWith("/dist/tickwave-decode-worker.js")));
  expect(await decoding()).toBe(false);
  const circle = page.locator('#c g.tw-series[data-series="a"] circle.tw-pt').first();
  const box = (await page.locator("#c svg.tw-plot").boundingBox())!;
  await page.mouse.move(box.x + Number(await circle.getAttribute("cx")) + 3, box.y + Number(await circle.getAttribute("cy")) + 3);
  const inset = page.locator("#c .tw-pop tickwave-inset");
  await expect(inset.locator("figcaption")).toHaveText("A late read");
  await settled(inset);
  expect(await annotation(inset)).toMatchObject({ label: LATE.label, start: LATE.start, end: LATE.end });
  expect(await decoding()).toBe(true);
});

test.describe("a decoded item cited directly", () => {
  const note = (inset: Locator) =>
    inset.evaluate((i) => {
      const n = i.shadowRoot!.querySelector<HTMLElement>(".decoded-note")!;
      return n.hidden ? null : n.textContent;
    });
  const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; start: number; end: number | null } | null }).selectedItem);

  /** The captions an inset showed from its first frame on, and its heights. */
  const watchFrames = (page: Page) =>
    page.addInitScript(() => {
      const w = window as unknown as { captions: string[]; heights: number[] };
      [w.captions, w.heights] = [[], []];
      const watch = () => {
        const i = document.querySelector<HTMLElement>("#i0");
        if (i?.shadowRoot?.querySelector("canvas")?.style.height) {
          const c = i.shadowRoot.querySelector("figcaption")!.textContent!;
          if (w.captions[w.captions.length - 1] !== c) w.captions.push(c);
          if (w.heights[w.heights.length - 1] !== i.offsetHeight) w.heights.push(i.offsetHeight);
        }
        requestAnimationFrame(watch);
      };
      requestAnimationFrame(watch);
    });
  const frames = (page: Page) =>
    page.evaluate(() => {
      const w = window as unknown as { captions: string[]; heights: number[] };
      return { captions: w.captions, heights: w.heights };
    });

  test("in an inset: current from the record, its item's span, and its label for its caption from the first frame; missing, the decode's words in its note and the citation for its caption", async ({ page }) => {
    await watchFrames(page);
    await open(page, `inset=${CITED}`);
    const inset = page.locator("#i0");
    await settled(inset);
    expect(await annotation(inset)).toMatchObject({ id: CITED, start: LATE.start, end: LATE.end, label: ITEM });
    await expect(inset.locator("figcaption")).toHaveText(ITEM);
    expect(await note(inset)).toBeNull();
    expect((await frames(page)).captions).toEqual([ITEM]);
    await open(page, `inset=${NONE}`);
    await settled(inset);
    expect(await note(inset)).toMatch(/^missing, /);
    await expect(inset.locator("figcaption")).toHaveText(NONE);
  });

  test("in an inset: without the record, pending while the pass is behind it, then current, its caption and height held", async ({ page }) => {
    await watchFrames(page);
    await open(page, `src=${BUNDLE}&inset=${CITED}&tag=${tag()}&after=0&until=60&stall=80`);
    const inset = page.locator("#i0");
    await settled(inset);
    // From the window decoded ahead of the pass, which the reads held back keep it behind for
    // longer than the first frame waits: the item's span, the citation for its caption.
    expect(await annotation(inset)).toMatchObject({ id: CITED, start: LATE.start, end: LATE.end });
    await expect(inset.locator("figcaption")).toHaveText(CITED);
    await expect.poll(async () => (await annotation(inset))?.label, { timeout: 30_000 }).toBe(ITEM);
    // Current now, its caption still the one it first laid out with, and nothing moved.
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const { captions, heights } = await frames(page);
    expect(captions).toEqual([CITED]);
    expect(heights).toHaveLength(1);
  });

  test("in an inset: without the record, found in a window decoded ahead of the pass, its first frame waits for the pass, 500 ms at most, and has its item's label for its caption", async ({ page }) => {
    // swd-long with a sidecar of SWD and its sessions: a stretch at 23 ms, which the pass reaches
    // soon after the inset finds it. Its label as the pass gives it as it closes: its group, which
    // its fuller label reads, closes at the recording's end.
    const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/swd-long.tickwave"], { encoding: "utf8" }))![0];
    const sidecar = [
      'format = "tickwave-annotations/1.1"',
      `recording_id = "${id}"`,
      "",
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
      "",
      '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }',
    ].join("\n");
    await page.route("**/fixtures/d4-sessions.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
    // The captions from the first frame on, when it drew, and when the decode worker answered
    // each cite, the inset's find's.
    await page.addInitScript(() => {
      const w = window as unknown as { captions: string[]; first: number | null; cited: number[] };
      [w.captions, w.first, w.cited] = [[], null, []];
      const Base = window.Worker;
      window.Worker = class extends Base {
        readonly cites = new Set<number>();
        constructor(url: string | URL, options?: WorkerOptions) {
          super(url, options);
          this.addEventListener("message", (e: MessageEvent<{ id?: number }>) => {
            if (e.data.id !== undefined && this.cites.delete(e.data.id)) w.cited.push(performance.now());
          });
        }
        override postMessage(m: unknown, ...rest: unknown[]) {
          const r = m as { id?: number; op?: string };
          if (r?.op === "cite" && r.id !== undefined) this.cites.add(r.id);
          return (super.postMessage as (...a: unknown[]) => void)(m, ...rest);
        }
      };
      const watch = () => {
        const i = document.querySelector<HTMLElement>("#i");
        if (i?.shadowRoot?.querySelector("canvas")?.style.height) {
          w.first ??= performance.now();
          const c = i.shadowRoot.querySelector("figcaption")!.textContent!;
          if (w.captions[w.captions.length - 1] !== c) w.captions.push(c);
        }
        requestAnimationFrame(watch);
      };
      requestAnimationFrame(watch);
    });
    const cited = "sessions/stretch/23039953";
    const label = "A read-data period of 256 ns";
    await page.goto(`/e2e/pages/inset.html?src=fixtures/swd-long.tickwave&annotations=fixtures/d4-sessions.annotations.toml&annotation=${cited}`);
    const inset = page.locator("#i");
    await settled(inset);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const { captions, first, cited: answered } = await page.evaluate(() => {
      const w = window as unknown as { captions: string[]; first: number; cited: number[] };
      return { captions: w.captions, first: w.first, cited: w.cited };
    });
    expect(captions, "the captions from the first frame on").toHaveLength(1);
    // Where the pass is slow, as on a busy machine, the first frame waits 500 ms after the find's
    // last cite, then takes the citation.
    if (captions[0] === cited) expect(first - answered.at(-1)!, "the first frame's wait for the pass").toBeGreaterThanOrEqual(495);
    else expect(captions, "the captions from the first frame on").toEqual([label]);
    await expect.poll(async () => (await annotation(inset))?.label ?? "", { timeout: 20_000 }).toMatch(new RegExp(`^${label}`));
  });

  test("in a reference with a view: the view describes it by its item's label, and where the view's settings lose it, the line and its control", async ({ page }) => {
    await open(page, `view&window=${AROUND}&ref=${CITED}`);
    const view = page.locator("#v");
    await settled(view);
    const ref = page.locator("#r");
    await expect(ref).toHaveAttribute("aria-description", ITEM);
    const text = (await recipe(view))!;
    await setRecipe(view, withTurnaround(text, 2));
    await expect.poll(() => turnaround(view)).toEqual([[2, "pass"]]);
    await ref.evaluate((r) => (r as HTMLElement).focus());
    const line = ref.locator('[part="differs"]');
    await expect.poll(() => line.locator(".state").textContent()).toMatch(/^In the view: missing, /);
    const words = line.locator("button .held > span:not(.widest)");
    await expect(words).toHaveText("Use the recording's settings");
    await line.locator("button").click();
    await expect.poll(() => turnaround(view)).toEqual([[1, "record"]]);
    await expect(words).toHaveText("Use my settings");
    await expect.poll(() => line.locator(".state").textContent()).toBe(`In the view: current: ${ITEM}`);
  });

  test("in a reference without a view: described by the citation, then by its item's label once its popover has shown it", async ({ page }) => {
    await open(page, `ref=${CITED}`);
    const ref = page.locator("#r");
    await expect(ref).toHaveAttribute("aria-description", CITED);
    await ref.evaluate((r) => (r as HTMLElement).focus());
    const inset = ref.locator("tickwave-inset");
    await settled(inset);
    await page.keyboard.press("Escape");
    await expect(ref).toHaveAttribute("aria-description", ITEM);
  });

  test("in a reference removed before its prefetch lands: no following the view", async ({ page }) => {
    await open(page, `view&window=${AROUND}&ref=${CITED}`);
    const view = page.locator("#v");
    await settled(view);
    // The reference that stays: the view describes it by its item's label.
    await expect(page.locator("#r")).toHaveAttribute("aria-description", ITEM);
    // Another to it, its own recording's reads held 2 s, removed once it has asked for them.
    const t = tag();
    await page.evaluate(
      async ([src, cited]) => {
        const r = Object.assign(document.createElement("tickwave-ref"), { textContent: "gone" });
        for (const [k, v] of [["for", "v"], ["src", src], ["annotation", cited]]) r.setAttribute(k, v);
        document.body.append(r);
        (window as unknown as { gone: HTMLElement }).gone = r;
        await new Promise((f) => requestAnimationFrame(() => requestAnimationFrame(f)));
        r.remove();
      },
      [`/${RECORD}?tag=${t}&after=0&stall=2000`, CITED],
    );
    // Its reads answered, its prefetch lands off the page: described by its citation alone, as
    // nothing on the page follows the view for it.
    const log = new URL(`/__log?tag=${t}`, page.url()).href;
    await expect.poll(async () => {
      const reads = (await (await fetch(log)).json()) as { status: number }[];
      return reads.length > 0 && reads.every((r) => r.status !== 0);
    }, { timeout: 15_000 }).toBe(true);
    await page.waitForTimeout(1000);
    expect(await page.evaluate(() => (window as unknown as { gone: HTMLElement }).gone.getAttribute("aria-description"))).toBe(CITED);
  });

  test("in a chart's popover, the inset's caption follows the point: each item cited directly takes its own", async ({ page }) => {
    // Two points' evidence, each a decoded item cited directly: late-read's, and the DP read before it.
    const OTHER = { citation: "wire/transfer/48003834", label: "Read DP 0x0C: OK, 0xD4F7C36E" };
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/e2e/pages/evidence.html");
    const chart = page.locator("#c");
    await chart.evaluate((c) => (c as unknown as { settled(): Promise<void> }).settled());
    await chart.evaluate(
      async (c, [src, cited, other]) => {
        const data = await (await fetch("/fixtures/evidence.chart.json")).json();
        data.series[0].points[0].evidence = { recording: src, annotation: cited };
        data.series[0].points[1].evidence = { recording: src, annotation: other };
        (c as HTMLElement & { data: unknown }).data = data;
      },
      [`/${RECORD}`, CITED, OTHER.citation],
    );
    const box = (await page.locator("#c svg.tw-plot").boundingBox())!;
    const inset = page.locator("#c .tw-pop tickwave-inset");
    for (const [k, label] of [[0, ITEM], [1, OTHER.label], [0, ITEM]] as const) {
      const circle = page.locator('#c g.tw-series[data-series="a"] circle.tw-pt').nth(k);
      await page.mouse.move(box.x + Number(await circle.getAttribute("cx")) + 3, box.y + Number(await circle.getAttribute("cy")) + 3);
      await expect(inset.locator("figcaption")).toHaveText(label);
      await settled(inset);
    }
  });

  test("in a reference: its popover's inset shows the item, and Enter opens the view at it, selected", async ({ page }) => {
    await open(page, `view=closed&ref=${CITED}`);
    const ref = page.locator("#r");
    await ref.evaluate((r) => (r as HTMLElement).focus());
    await expect(ref.locator('[part="popover"]')).toBeVisible();
    const inset = ref.locator("tickwave-inset");
    await settled(inset);
    await expect(inset.locator("figcaption")).toHaveText(ITEM);
    await page.keyboard.press("Enter");
    const view = page.locator("#v");
    await expect(view).toHaveAttribute("open");
    await expect.poll(() => selected(view)).toMatchObject({ citation: CITED, start: LATE.start, end: LATE.end });
  });

  test("in a view's window: opens at the item, selected, with a quarter of its span either side", async ({ page }) => {
    await open(page, `view&window=${CITED}`);
    const view = page.locator("#v");
    await settled(view);
    await expect.poll(() => selected(view)).toMatchObject({ citation: CITED, start: LATE.start, end: LATE.end });
    const w = await viewWindow(view);
    const quarter = (LATE.end - LATE.start) / 4;
    expect([w.start, w.end].map(Math.round)).toEqual([LATE.start - quarter, LATE.end + quarter].map(Math.round));
  });

  test("in a view's window: missing, nothing selected, the shelf saying why, and no annotation asked for", async ({ page }) => {
    await page.addInitScript(() => {
      const w = window as unknown as { errors: string[] };
      w.errors = [];
      document.addEventListener("tickwave-error", (e) => w.errors.push((e as CustomEvent<{ message: string }>).detail.message));
    });
    await open(page, `view&window=${NONE}`);
    const view = page.locator("#v");
    await settled(view);
    await expect(details(view).locator(".note")).toHaveText(new RegExp(`^${NONE}: missing, `));
    expect(await selected(view)).toBeNull();
    expect(await page.evaluate(() => (window as unknown as { errors: string[] }).errors)).toEqual([]);
  });
});

// swd-long's record holds SWD's chain alone. A sidecar that stacks ADIv5 on SWD takes the record's
// overview but not its checkpoints, so an alias of a transfer waits for the pass, and the record's
// overview decides which windows the decode derives: the 12 ms window a citation from the whole
// recording answers for 1000 points is one it doesn't at an inset's 240.
test.describe("an inset about 240 px wide, on an alias the pass hasn't reached", () => {
  test.use({ viewport: { width: 300, height: 700 } });
  const SRC = "fixtures/swd-long.record.tickwave";
  const SIDECAR = "fixtures/swd-long-adiv5.annotations.toml";

  async function stacked(page: Page, strip: boolean): Promise<Locator> {
    const id = execFileSync(CLI, ["info", SRC], { encoding: "utf8" }).match(/blake3:[0-9a-f]+/)![0];
    const text =
      `format = "tickwave-annotations/1.1"\nrecording = "swd-long.record.tickwave"\nrecording_id = "${id}"\n\n` +
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
      '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
      `[[annotation]]\nid = "late"\nref = "wire/transfer/${LATE_ANCHOR}"\nlabel = "A late read"\n`;
    await page.route(`**/${SIDECAR}`, (route) => route.fulfill({ status: 200, contentType: "text/plain", body: text }));
    // Each citation the inset asks, with the width it carried; with `strip`, the first goes
    // without its window, as the decode would answer it for 1000 points.
    await page.addInitScript((strip) => {
      const w = window as unknown as { cites: (number | null)[] };
      w.cites = [];
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
        const msg = m as { op?: string; window?: { width: number } };
        if (msg?.op === "cite") {
          const first = w.cites.length === 0;
          w.cites.push(strip && first ? null : (msg.window?.width ?? null));
          if (strip && first) {
            const { window: _, ...without } = msg;
            return (post as (...a: unknown[]) => void).call(this, without, ...rest);
          }
        }
        return (post as (...a: unknown[]) => void).call(this, m, ...rest);
      };
    }, strip);
    // The pass held back, so the alias waits for it while the inset finds its item.
    await page.goto(`/e2e/pages/inset.html?src=${SRC}&annotations=${SIDECAR}&annotation=late&tag=${tag()}&after=0&until=400&stall=40`);
    const inset = page.locator("#i");
    await settled(inset);
    return inset;
  }
  const cites = (page: Page) => page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);

  test("cites the alias with its own window and width, and finds the item in the first window the decode answers", async ({ page }) => {
    const inset = await stacked(page, false);
    expect(await annotation(inset)).toMatchObject({ id: "late", start: LATE.start, end: LATE.end });
    const asked = await cites(page);
    expect(asked[0]).toBeGreaterThan(200);
    expect(asked[0]).toBeLessThan(300);
    expect(asked).toHaveLength(2);
  });

  test("answered first for 1000 points, follows the narrower window the decode answers then, and finds the item", async ({ page }) => {
    const inset = await stacked(page, true);
    expect(await annotation(inset)).toMatchObject({ id: "late", start: LATE.start, end: LATE.end });
    const asked = await cites(page);
    expect(asked[0]).toBeNull();
    expect(asked).toHaveLength(3);
  });
});

/** SWD and its sessions, as a sidecar's tables. */
const SESSIONS_TABLES = `[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
`;

/** An inset of an alias of the sessions' stretch at `anchor` on swd-long, which has no decode
 * record, its sidecar served by the test: the decode worker's window requests, whether each is
 * drawn, and each one's answer as the sessions' stretch row (lanes 5 to 7) laid it, by start. */
async function insetOfStretch(page: Page, anchor: number): Promise<{ drawn: boolean; stretches: [number, number][] }[]> {
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/swd-long.tickwave"], { encoding: "utf8" }))![0];
  const sidecar = `format = "tickwave-annotations/1.1"\nrecording = "swd-long.tickwave"\nrecording_id = "${id}"\n\n${SESSIONS_TABLES}\n[[annotation]]\nid = "stretch"\nref = "sessions/stretch/${anchor}"\nlabel = "A stretch"\n`;
  await page.route("**/zz-stretch.annotations.toml", (route) => route.fulfill({ body: sidecar, contentType: "text/plain" }));
  await page.addInitScript(() => {
    const asked = new Map<number, boolean>();
    const answers: { drawn: boolean; stretches: [number, number][] }[] = [];
    (window as unknown as { answers: typeof answers }).answers = answers;
    const Real = window.Worker;
    window.Worker = class extends Real {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (!String(url).includes("decode")) return;
        const post = this.postMessage.bind(this);
        this.postMessage = (m: { op?: string; id: number; window?: { drawn?: boolean } }, ...rest: unknown[]) => {
          if (m?.op === "window") asked.set(m.id, m.window?.drawn !== false);
          return (post as (...a: unknown[]) => void)(m, ...rest);
        };
        type Item = { start: number; lane: number | null; row: number };
        let items: Item[] = [];
        this.addEventListener("message", (e: MessageEvent) => {
          const m = e.data as { id?: number; lanes?: { analysis: number; items?: (Item | number)[] }[] };
          // An item as it was in the answer before is its place there.
          const before = items;
          items = m.lanes?.find((l) => l.analysis === 1)?.items?.map((i) => (typeof i === "number" ? before[i] : i)) ?? before;
          if (m.id === undefined || !asked.has(m.id) || !m.lanes) return;
          const stretches = items.filter((i) => i.row === 5 && i.lane !== null).map((i) => [i.start, i.lane!] as [number, number]);
          answers.push({ drawn: asked.get(m.id)!, stretches: stretches.sort((a, b) => a[0] - b[0]) });
        });
      }
    };
  });
  await page.goto(`/e2e/pages/inset.html?src=fixtures/swd-long.tickwave&annotations=zz-stretch.annotations.toml&annotation=stretch`);
  await settled(page.locator("#i"));
  return page.evaluate(() => (window as unknown as { answers: { drawn: boolean; stretches: [number, number][] }[] }).answers);
}

test("an inset's first frame lays its window's lanes afresh, whatever the windows asked to find its item laid", async ({ page }) => {
  test.skip(!existsSync(CLI), "needs target/release/tickwave for the recording's content id");
  // The third of four stretches, each meeting the next: a window from the first lays the second
  // on the row's second lane, where the inset's own window, from the second, lays it first.
  const answers = await insetOfStretch(page, 23_039_953);
  expect(answers.some((a) => !a.drawn), "a window asked to find the stretch").toBe(true);
  const first = answers.find((a) => a.drawn);
  expect(first?.stretches.length, "stretches in the window drawn first").toBeGreaterThan(1);
  // Laid afresh, the stretches, each meeting the next, alternate from the row's first lane.
  expect(first!.stretches.map(([, lane], k) => lane - (k % 2))).toEqual(first!.stretches.map(() => 5));
});

test("an item that runs past an inset's window has a break in its edge and no question mark, which the view gives it", async ({ page }) => {
  test.skip(!existsSync("fixtures/cjtag.record.tickwave"), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");
  await page.addInitScript(() => {
    const w = window as unknown as { texts: Set<string> };
    w.texts = new Set();
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      w.texts.add(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
  });
  // The scan format in force runs on past the frame the inset shows.
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", "fixtures/cjtag.record.tickwave"], { encoding: "utf8" }))![0];
  const sidecar = `format = "tickwave-annotations/1.1"\nrecording_id = "${id}"\n\n${readFileSync("fixtures/cjtag.recipe.toml", "utf8")}`;
  await page.route("**/fixtures/cjtag.annotations.toml", (r) => r.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const source = "src=fixtures/cjtag.record.tickwave&annotations=fixtures/cjtag.annotations.toml";
  const texts = () => page.evaluate(() => [...(window as unknown as { texts: Set<string> }).texts]);
  const format = expect.stringMatching(/^OScan1/);

  await page.goto(`/e2e/pages/inset.html?${source}&annotation=cjtag/frame/12675`);
  await settled(page.locator("#i"));
  await expect.poll(texts).toContainEqual(format);
  expect(await texts()).not.toContain("?");

  await page.goto(`/e2e/pages/view.html?open&${source}&window=12500%2013300`);
  await settled(page.locator("#v"));
  await unfold(page.locator("#v"), "cJTAG");
  await expect.poll(texts).toContainEqual(format);
  expect(await texts()).toContain("?");
});
