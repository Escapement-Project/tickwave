// The docs' figures: screenshots and short clips of the viewer, taken from the built site by
// driving it as a reader would. Run it again whenever the UI changes, after `npm run build`:
//
//   node scripts/doc-figures.ts            every page's figures
//   node scripts/doc-figures.ts --check    the facts the docs quote, without writing figures
//
// Each figure is written for the day and the night face, as site/docs/img/<page>/<name>-day.webp
// and -night.webp; a clip as <name>-<face>.mp4 with its last frame as the .webp beside it. The
// stills and posters are taken in one pass at SCALE, the clips in a second at CLIP_SCALE. The
// script also checks the facts the docs quote about what it shows (a heading, a citation, a time)
// and stops where one no longer holds, so a UI change that makes a doc wrong fails here.
// It needs ffmpeg on the PATH, with libwebp and libx264.

import { chromium, type CDPSession, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import send from "send";

const web = fileURLToPath(new URL("..", import.meta.url));
const site = join(web, "dist", "site");
const imgRoot = join(web, "..", "site", "docs", "img");
const check = process.argv.includes("--check");
/** The content id of the SWD example, identify-swd.tickwave, which a sidecar written for it names. */
const IDENTIFY_SWD_ID = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
/** And of the decoders' UART lines, testdata/decoders/uart.tickwave. */
const UART_LINES_ID = "blake3:489cbd8318126d5ddd84b07b238e00850ad88899ff18fb5f0b9dd188968dc5d9";
const JTAG_DAP_ID = "blake3:d04329d8f8ebdc8db1b57c72402dfa4c91596c612c0ab2269b09b309fd9605b4";
const CAN_ID = "blake3:a59270d9e5ff16e409a22fa28828fee705935c511b4c920e8dc71a98ae92aa17";

/** The viewport every figure is taken in, and its pixel ratio: a figure shows at the size it was
 * taken at, the docs' column width (720 px) at most, so a 900 px page keeps the UI's text close to
 * the size it reads at. On the Open page a view keeps its own height at 900, where from 901 it has
 * the window's. site.ts sizes a WebP by SCALE, its FIGURE_SCALE. A clip's frames are taken
 * from a page rendered at CLIP_SCALE, as a page rendered at 3x gives too few for a smooth clip
 * (about 10 a second, against 20 at 2x); its poster is a still, from the stills' pass. */
const VIEWPORT = { width: 900, height: 640 };
const SCALE = 3;
const CLIP_SCALE = 2;
const FACES = ["day", "night"] as const;
type Face = (typeof FACES)[number];
/** Which figures this pass takes: the stills and the clips' posters, or the clips. */
let pass: "stills" | "clips" = "stills";
/** The clips' pass's own session on its page. A screenshot at a scale sets the page's pixel ratio
 * back to its session's, and a session without one gives 1: a canvas sized meanwhile stays at 1x
 * (an inset opened in a clip came out pixelated). So this session holds CLIP_SCALE itself. */
let recorder: CDPSession | null = null;

/** web/dist/site, a scratch folder for a page a figure needs, and web/dist as /dist/, for the
 * chart's module, which the site doesn't carry: served from one origin. */
const scratch = mkdtempSync(join(tmpdir(), "tickwave-doc-figures-"));
const server = createServer((req, res) => {
  const path = new URL(req.url ?? "/", "http://127.0.0.1").pathname;
  const [root, rest] = path.startsWith("/scratch/") ? [scratch, path.slice("/scratch".length)] : path.startsWith("/dist/") ? [join(web, "dist"), path.slice("/dist".length)] : [site, path];
  send(req, rest, { root }).pipe(res);
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const base = `http://127.0.0.1:${(server.address() as { port: number }).port}`;

function fail(what: string): never {
  throw new Error(`doc-figures: ${what}. The doc that quotes it needs updating with the figures.`);
}

/** Blurs the focused element, inside a shadow root too: a shadow host's own blur() leaves the
 * element in its shadow root focused. */
function unfocus(page: Page): Promise<void> {
  return page.evaluate(() => {
    let e: Element | null = document.activeElement;
    while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
    (e as HTMLElement | null)?.blur();
  });
}

/** Fails unless every canvas on the page was sized at the pass's pixel ratio: a canvas sized while
 * the ratio was another stays at it, and a figure would show it scaled. */
async function ratiosHold(page: Page): Promise<void> {
  const scale = pass === "stills" ? SCALE : CLIP_SCALE;
  const ratios = await page.evaluate(() => {
    const out: number[] = [];
    const walk = (r: Document | ShadowRoot) => {
      for (const e of r.querySelectorAll("*")) {
        if (e instanceof HTMLCanvasElement && e.getBoundingClientRect().width > 0) out.push(e.width / e.getBoundingClientRect().width);
        if (e.shadowRoot) walk(e.shadowRoot);
      }
    };
    walk(document);
    return out;
  });
  if (ratios.some((r) => Math.abs(r - scale) > 0.05)) fail(`a canvas drawn at ${ratios.join(", ")} pixels a CSS pixel, not ${scale}`);
}

/** Waits for a view's line over the plot (its keys, how to zoom), which shows for a couple of
 * seconds, to go. */
async function hintGone(page: Page): Promise<void> {
  await page.waitForFunction(() => [...document.querySelectorAll("tickwave-view")].every((v) => !v.shadowRoot?.querySelector(".hint.shown")), undefined, { timeout: 10_000 });
}

/** A still of `target`, or of the box around every element of a list, `pad` pixels wider each way,
 * as lossless WebP. The page is at its top and the viewport as tall as the figure's foot needs, so
 * nothing sticky lands in it. With `keep`, the page stays as it is, the focus, the pointer and what
 * they opened with it: the figure has to be in the window already. */
async function still(page: Page, target: Locator | Locator[], file: string, pad = 0, keep = false): Promise<void> {
  if (check || pass === "clips") return;
  const png = join(scratch, "still.png");
  const all = Array.isArray(target) ? target : [target];
  if (!keep) {
    // Nothing focused, so a view shows no keys hint, and the pointer out of the way.
    await unfocus(page);
    await page.mouse.move(1, 1);
    await hintGone(page);
    await page.waitForTimeout(400);
    const foot = Math.max(...(await Promise.all(all.map((l) => l.evaluate((e) => e.getBoundingClientRect().bottom + scrollY)))));
    if (foot + pad > VIEWPORT.height) await page.setViewportSize({ width: VIEWPORT.width, height: Math.ceil(foot + pad) + 16 });
    await page.evaluate(() => scrollTo(0, 0));
    await page.waitForTimeout(300);
  }
  await ratiosHold(page);
  if (Array.isArray(target)) {
    const boxes = await Promise.all(all.map(boxOf));
    const x = Math.min(...boxes.map((b) => b.x)) - pad, y = Math.min(...boxes.map((b) => b.y)) - pad;
    const right = Math.max(...boxes.map((b) => b.x + b.width)) + pad, bottom = Math.max(...boxes.map((b) => b.y + b.height)) + pad;
    await page.screenshot({ path: png, clip: { x, y, width: right - x, height: bottom - y }, animations: "disabled" });
  } else await target.screenshot({ path: png, animations: "disabled" });
  await page.setViewportSize(VIEWPORT);
  await page.waitForTimeout(300);
  execFileSync("ffmpeg", ["-v", "error", "-y", "-i", png, "-c:v", "libwebp", "-lossless", "1", "-compression_level", "6", file]);
}

/** A clip of `region` (viewport pixels, taken before `act` runs) while `act` runs. In the clips'
 * pass: screenshots as fast as Chromium gives them, each shown for as long as it lasted, as H.264
 * MP4. In the stills' pass: the poster beside it, the region once `act` is done. */
async function clip(page: Page, region: () => Promise<{ x: number; y: number; width: number; height: number }>, file: string, act: () => Promise<void>): Promise<void> {
  if (check) return act();
  const r = await region();
  if (pass === "stills") {
    await act();
    await page.waitForTimeout(1000);
    await ratiosHold(page);
    const png = join(scratch, "poster.png");
    await page.screenshot({ path: png, clip: r, animations: "disabled" });
    execFileSync("ffmpeg", ["-v", "error", "-y", "-i", png, "-c:v", "libwebp", "-lossless", "1", "-compression_level", "6", file.replace(/\.mp4$/, ".webp")]);
    return;
  }
  // The page renders at CLIP_SCALE, which the scale multiplies: 1 takes it as rendered.
  const cdp = recorder!;
  const at = await page.evaluate(() => ({ x: scrollX, y: scrollY }));
  const area = { x: r.x + at.x, y: r.y + at.y, width: Math.floor(r.width / 2) * 2, height: Math.floor(r.height / 2) * 2, scale: 1 };
  const frames: { data: string; t: number }[] = [];
  let going = true;
  const taking = (async () => {
    while (going) {
      const t = Date.now();
      const { data } = await cdp.send("Page.captureScreenshot", { format: "png", clip: area, optimizeForSpeed: true });
      frames.push({ data, t });
    }
  })();
  await page.waitForTimeout(400);
  await act();
  await page.waitForTimeout(1000);
  going = false;
  await taking;
  await ratiosHold(page);
  if (frames.length < 2) fail(`the clip ${file} caught ${frames.length} frames`);
  const dir = mkdtempSync(join(scratch, "frames-"));
  const name = (i: number) => join(dir, `${String(i).padStart(5, "0")}.png`);
  const list: string[] = ["ffconcat version 1.0"];
  frames.forEach((f, i) => {
    writeFileSync(name(i), Buffer.from(f.data, "base64"));
    const next = frames[i + 1]?.t ?? f.t + 1000;
    list.push(`file '${name(i)}'`, `duration ${(Math.max(1000 / 60, next - f.t) / 1000).toFixed(4)}`);
  });
  list.push(`file '${name(frames.length - 1)}'`);
  writeFileSync(join(dir, "list.txt"), list.join("\n"));
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", join(dir, "list.txt"), "-vf", "fps=30", "-c:v", "libx264", "-crf", "20", "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an", file]);
  rmSync(dir, { recursive: true });
}

/** A pointer drawn on the page, where the mouse is: a screenshot leaves the real one out. */
async function drawPointer(page: Page): Promise<void> {
  await page.addInitScript(() => {
    addEventListener("DOMContentLoaded", () => {
      const p = document.createElement("div");
      p.setAttribute("aria-hidden", "true");
      p.style.cssText = "position:fixed;left:-40px;top:-40px;width:18px;height:24px;pointer-events:none;z-index:2147483647;";
      p.innerHTML = '<svg viewBox="0 0 18 24" width="18" height="24"><path d="M1 1 L1 19 L6 14.5 L9.5 22 L12.5 20.7 L9 13.4 L15.5 13.4 Z" fill="#fff" stroke="#000" stroke-width="1.4" stroke-linejoin="round"/></svg>';
      document.body.append(p);
      addEventListener("mousemove", (e) => p.style.translate = `${e.clientX + 40}px ${e.clientY + 40}px`, { capture: true, passive: true });
    });
  });
}

/** The page x of tick `t`, from the view's own mapping. */
function xOf(view: Locator, t: number): Promise<number> {
  return view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(x);
    const [a, b] = [c.x + c.width * 0.4, c.x + c.width * 0.6];
    const [ta, tb] = [at(a), at(b)];
    return a + ((t - ta) / (tb - ta)) * (b - a);
  }, t);
}

/** Where `l` is on the page. */
async function boxOf(l: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  const b = await l.boundingBox();
  if (!b) fail(`${l} isn't on the page`);
  return b;
}

/** Stops where a popover covers any of `under`: a figure shows the page clear of what opened on it. */
async function clearOf(popover: Locator, ...under: Locator[]): Promise<void> {
  const a = await boxOf(popover);
  for (const l of under) {
    const b = await boxOf(l);
    if (a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height) fail(`the popover covers ${l}`);
  }
}

/** A y inside channel row `i` of a view, just above the handle at the row's lower edge. */
async function rowY(view: Locator, i: number): Promise<number> {
  const handles = view.locator(".row-handle");
  if ((await handles.count()) <= i) fail(`the view has no channel row ${i}`);
  return (await boxOf(handles.nth(i))).y - 10;
}

/** Shows `start` to `end`, in ticks, in the view. */
function setWindow(view: Locator, start: number, end: number): Promise<void> {
  return view.evaluate((v, [s, e]) => (v as unknown as { setWindow(s: number, e: number): void }).setWindow(s, e), [start, end]);
}

/** Waits for the view to have drawn what it shows. */
async function settled(view: Locator): Promise<void> {
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await view.page().waitForTimeout(300);
}

/** Opens the Open page on `query` and waits for its view to have the recording's summary. */
async function openPage(page: Page, query: string): Promise<Locator> {
  await page.goto(`${base}/open.html?${query}`);
  const view = page.locator("tickwave-view").first();
  await page.waitForFunction((v) => (v as unknown as { summary: unknown }).summary !== null, await view.elementHandle());
  await page.waitForTimeout(500);
  return view;
}

/** Waits for the view's decode to have nothing left to do. */
async function decoded(view: Locator): Promise<void> {
  await view.page().waitForFunction((v) => {
    const d = (v as unknown as { decoders: { id: string }[] }).decoders;
    return d.length > 0 && !v.shadowRoot!.querySelector(".pass:not([hidden]) progress");
  }, await view.elementHandle(), { timeout: 30_000 });
  await view.page().waitForTimeout(500);
}

/** Getting started (site/docs/getting-started.md): the SWD example on the Open page decoded with the
 * SWD stack, a transfer selected and cited. */
async function gettingStarted(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "getting-started");
  mkdirSync(dir, { recursive: true });
  const f = (name: string, ext = "webp") => join(dir, `${name}-${face}.${ext}`);

  await page.goto(`${base}/open.html?src=fixtures/identify-swd.tickwave`);
  const view = page.locator("tickwave-view").first();
  await page.waitForFunction((v) => (v as unknown as { summary: unknown }).summary !== null, await view.elementHandle());
  await page.waitForTimeout(800);
  await unfocus(page);
  await page.mouse.move(5, 5);
  const viewer = page.locator("#view");

  // Add decoder…, "swd" typed: SWD, and the stack.
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.locator("input.find").fill("swd");
  const offered = await dialog.locator("[role=option] .label").allTextContents();
  if (!offered.includes("SWD") || !offered.includes("SWD, ADIv5, MEM-AP")) fail(`"swd" offers ${JSON.stringify(offered)}`);
  await still(page, dialog, f("add"));

  // The stack's form: its inputs on SWCLK and SWDIO, each channel with its edges.
  await dialog.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^SWD, ADIv5, MEM-AP$/ }) }).click();
  const save = dialog.getByRole("button", { name: "Save", exact: true });
  await save.waitFor();
  await page.waitForTimeout(200);
  await still(page, dialog, f("form"));
  await save.click();
  await decoded(view);
  await page.mouse.move(5, 5);
  await still(page, viewer, f("decoded"));

  // Click to zoom in, on the SWD track's columns near 377 ms.
  // The rows' names are drawn on the canvas; the track's name sits on its first row, transfers.
  const transfers = view.locator(".track-name > button.name").and(view.getByRole("button", { name: "SWD", exact: true }));
  const rowY = async () => { const b = await boxOf(transfers); return b.y + b.height / 2; };
  const region = async () => {
    const v = await boxOf(viewer);
    return { x: v.x, y: v.y, width: v.width, height: Math.min(v.height, VIEWPORT.height - v.y) };
  };
  await viewer.evaluate((e) => e.scrollIntoView({ block: "start" }));
  await clip(page, region, f("zoom", "mp4"), async () => {
    const x = await xOf(view, 377_100_000), y = await rowY();
    await page.mouse.move(x - 120, y + 40, { steps: 1 });
    await page.mouse.move(x, y, { steps: 20 });
    await page.waitForTimeout(900);
    await page.mouse.click(x, y);
    await page.waitForTimeout(1500);
  });

  // The first transfer selected: the panel's Selected tab. The zoom's tracks drawn first, so the
  // click lands on the transfer's box.
  await settled(view);
  const first = await xOf(view, 377_094_557 + 20_000);
  await page.mouse.click(first, await rowY());
  // The view takes the item once the decode worker has answered for it.
  await page.waitForFunction((v) => (v as unknown as { selectedItem: unknown }).selectedItem !== null, await view.elementHandle(), { timeout: 10_000 }).catch(() => {});
  const item = await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; label: string } | null }).selectedItem);
  if (item?.citation !== "swd/transfer/377095057") fail(`the first transfer's citation is ${item?.citation}`);
  if (!item.label.startsWith("Read DP 0x00: OK, 0x6BA02477")) fail(`the first transfer reads "${item.label}"`);
  await page.mouse.move(5, 5);
  const panel = view.locator('[part~="panel"]');
  await panel.evaluate((e) => e.scrollIntoView({ block: "end" }));
  await page.waitForTimeout(300);
  await still(page, viewer, f("selected"));

  // Edit annotations: the sidecar the Open page wrote, with the decoders added.
  await page.getByRole("button", { name: "Edit annotations" }).click();
  const download = page.locator("#sidecar-save");
  await download.waitFor();
  if ((await download.textContent()) !== "Download the sidecar") fail(`the editor's save reads "${await download.textContent()}"`);
  if ((await page.getByRole("button", { name: "Stop editing", exact: true }).count()) !== 1) fail("Edit annotations doesn't turn into Stop editing");
  const [file] = await Promise.all([page.waitForEvent("download"), download.click()]);
  if (file.suggestedFilename() !== "identify-swd.annotations.toml") fail(`the sidecar downloads as ${file.suggestedFilename()}`);
  const saved = join(scratch, "identify-swd.annotations.toml");
  await file.saveAs(saved);
  const text = readFileSync(saved, "utf8");
  if (!text.includes("[[decode]]")) fail("the sidecar downloaded holds no [[decode]] table");

  // The reference on a page, its inset open.
  writeFileSync(join(scratch, "ref.html"), `<!doctype html><html lang="en"><meta charset="utf-8">
<link rel="stylesheet" href="/tokens.css"><link rel="stylesheet" href="/base.css"><link rel="stylesheet" href="/doc.css">
<script type="module" src="/tickwave.js"></script>
<body><main style="padding: 32px 40px"><article class="doc"><p>The probe's <tickwave-ref src="/fixtures/identify-swd.tickwave" annotations="/scratch/identify-swd.annotations.toml"
  annotation="swd/transfer/377095057">first read</tickwave-ref> asks for the debug port's ID.</p></article><div style="height: 480px"></div></main></body></html>`);
  await page.goto(`${base}/scratch/ref.html`);
  const ref = page.locator("tickwave-ref");
  await ref.waitFor();
  await page.waitForTimeout(500);
  const paragraph = page.locator("article p").first();
  const around = async () => { const p = await boxOf(paragraph); return { x: p.x - 24, y: p.y - 16, width: Math.min(VIEWPORT.width - p.x + 24, 640), height: p.height + 300 }; };
  await clip(page, around, f("inset", "mp4"), async () => {
    const b = await boxOf(ref);
    await page.mouse.move(b.x - 80, b.y + 60);
    await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 15 });
    await page.locator("tickwave-inset, [part~=inset]").first().waitFor({ timeout: 10_000 }).catch(() => undefined);
    await page.waitForTimeout(1500);
  });
}

/** The viewer (site/docs/viewer.md): the Open page's ways in, a GitHub attachment's two steps, a
 * channel read under the pointer, a span measured, annotations, SWD decoded into tracks, the List,
 * a track's dialog, the annotation editor and a persistence view. */
async function viewer(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "viewer");
  mkdirSync(dir, { recursive: true });
  const f = (name: string, ext = "webp") => join(dir, `${name}-${face}.${ext}`);
  const reading = (view: Locator) => view.locator('[part="reading"]');

  // The Open page's two ways in: an address, or files from this computer.
  await page.goto(`${base}/open.html`);
  const byUrl = page.locator("#by-url"), drop = page.locator("#drop");
  await drop.getByText("Choose files", { exact: true }).waitFor();
  if ((await byUrl.getByRole("button", { name: "Open", exact: true }).count()) !== 1) fail("the Open page's address form has no Open button");
  if ((await drop.locator("#choose-more button").count()) !== 1) fail("Choose files has no menu beside it");
  await still(page, [byUrl, drop], f("open"));

  // A GitHub attachment's address: the two steps, cut above the link to them, whose host is this
  // script's server.
  await page.goto(`${base}/open.html?src=${encodeURIComponent("https://github.com/user-attachments/files/123/capture.zip")}`);
  const attached = page.locator("#attached");
  await attached.waitFor();
  if ((await page.locator("#attached-title").textContent()) !== "Open capture.zip") fail(`the attachment's heading reads "${await page.locator("#attached-title").textContent()}"`);
  for (const step of ["Download it from GitHub", "Choose the file you downloaded"]) if ((await attached.getByText(step, { exact: true }).count()) !== 1) fail(`the attachment's steps have no "${step}"`);
  await still(page, [page.locator("#attached-title"), attached.locator("p.quiet").first()], f("github"), 16);

  // A pulse of SWCLK read under the pointer: its width and period, duty, frequency and 1/width.
  let view = await openPage(page, "src=fixtures/identify-swd.tickwave");
  await setWindow(view, 377_104_000, 377_116_000);
  await settled(view);
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await unfocus(page);
  await hintGone(page);
  const pointAt = async (x: number, y: number) => {
    await page.mouse.move(x - 30, y);
    await page.mouse.move(x, y, { steps: 4 });
    await reading(view).waitFor({ timeout: 5000 }).catch(() => undefined);
    await page.waitForTimeout(400);
  };
  // A high pulse of SWCLK, a little after 377.110 ms.
  await pointAt(await xOf(view, 377_110_250), await rowY(view, 0));
  const pulse = await reading(view).innerText();
  for (const word of ["duty", "1/width"]) if (!pulse.includes(word)) fail(`a pulse of SWCLK reads "${pulse}", without "${word}"`);
  if (!/Hz/.test(pulse)) fail(`a pulse of SWCLK reads "${pulse}", without a frequency`);
  await still(page, page.locator("#view"), f("pulse"), 0, true);

  // An analog row read where a pixel covers several samples: a bar from the least to the most,
  // on one of SWCLK's edges.
  view = await openPage(page, "src=fixtures/session50-cut.tickwave");
  await setWindow(view, 20_000, 24_000);
  await settled(view);
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await unfocus(page);
  await hintGone(page);
  const swclk = await rowY(view, 0), plot = await boxOf(view.locator(".plot"));
  const volts = (v: string) => { const m = /^(−?[\d.]+)\s(m?V)$/u.exec(v.trim()); return m ? Number(m[1].replace("−", "-")) / (m[2] === "mV" ? 1000 : 1) : NaN; };
  let analog = "";
  for (let x = plot.x + plot.width * 0.3; x < plot.x + plot.width * 0.7; x += 3) {
    await page.mouse.move(x, swclk);
    await page.waitForTimeout(60);
    const read = (await reading(view).isVisible()) ? await reading(view).innerText() : "";
    const [least, most] = read.split(/\sto\s/u).map(volts);
    // As the figure's text says: from below zero to over 4 V.
    if (least < 0 && most > 4) { analog = read; break; }
  }
  if (!analog) fail("no pixel on SWCLK's edges reads as a bar from below 0 V to over 4 V");
  await page.waitForTimeout(400);
  await still(page, page.locator("#view"), f("analog"), 0, true);

  // The synthetic rails and load, which their sidecar overlays: the rails in one row on one scale,
  // the load's current and power in another, each on its own, and the pointer on the rails reading
  // each of their traces at 17.5 ms, while the load is on.
  for (const n of ["overlaid.tickwave", "overlaid.annotations.toml"]) writeFileSync(join(scratch, n), readFileSync(join(web, "fixtures", n)));
  view = await openPage(page, "src=scratch/overlaid.tickwave&annotations=scratch/overlaid.annotations.toml");
  await settled(view);
  const heights = await view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => h.getAttribute("aria-label")));
  if (heights.join() !== "Height of Rails,Height of I / P,Height of EN") fail(`the overlaid fixture's rows are ${JSON.stringify(heights)}`);
  const scales = (await view.locator(".scale").evaluateAll((ss) => ss.map((s) => s.getAttribute("aria-label") ?? ""))).map((s) => s.replace(/ /g, " ").replace(/\. Up and down.*$/, ""));
  if (scales.join("|") !== "Scale of Rails, 1 V to 6 V|Scale of I / P, I 0 mA to 150 mA, P 0 mW to 400 mW") fail(`the overlaid rows' scales say ${JSON.stringify(scales)}`);
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await unfocus(page);
  await hintGone(page);
  await pointAt(await xOf(view, 17_500), await rowY(view, 0));
  const traces = (await reading(view).locator(":scope > div").allInnerTexts()).map((l) => l.trim().split(/\s/)[0]);
  if (traces.join() !== "V5,V3,V1") fail(`the rails' row reads ${JSON.stringify(traces)}, not V5, V3 and V1 a line each`);
  await still(page, page.locator("#view"), f("overlaid"), 0, true);

  // A span dragged along the time axis, and the readout under the view.
  view = await openPage(page, "src=fixtures/identify-swd.tickwave");
  await setWindow(view, 377_100_000, 377_140_000);
  await settled(view);
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await unfocus(page);
  await hintGone(page);
  const below = async () => {
    const v = await boxOf(page.locator("#view"));
    return { x: v.x, y: v.y, width: v.width, height: Math.min(v.height + 96, VIEWPORT.height - v.y) };
  };
  await clip(page, below, f("span", "mp4"), async () => {
    const plotBox = await boxOf(view.locator(".plot"));
    const axisY = plotBox.y + plotBox.height - 8;
    const [from, to] = [await xOf(view, 377_104_000), await xOf(view, 377_134_000)];
    await page.mouse.move(from - 60, axisY - 50, { steps: 1 });
    await page.mouse.move(from, axisY, { steps: 12 });
    await page.waitForTimeout(900);
    const hint = await view.locator('[part="hint"]').innerText();
    if (hint !== "Drag along the time axis, or Shift-drag on the plot, to select a span") fail(`the time axis says "${hint}"`);
    await page.mouse.down();
    await page.mouse.move(to, axisY, { steps: 24 });
    await page.mouse.up();
    await page.waitForTimeout(400);
    await page.mouse.move(10, axisY + 60, { steps: 6 });
    await page.waitForTimeout(800);
  });
  const readout = await view.locator('[part="readout"]').innerText();
  for (const word of ["Selection", "SWCLK", "edges", "count", "median", "clock", "mean of"]) if (!readout.includes(word)) fail(`a span's readout reads "${readout}", without "${word}"`);
  const readoutBox = await boxOf(view.locator('[part="readout"]')), shown = await below();
  if (readoutBox.y + readoutBox.height > shown.y + shown.height) fail("the span's clip ends above the readout's foot");

  // The SWD example with its sidecar: annotations over the probe attaching, SWDIO in who drives it,
  // the roles' key and the stepper.
  view = await openPage(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  await setWindow(view, 376_700_000, 377_160_000);
  await settled(view);
  const kind = await view.locator(".steps select.kind").inputValue(), count = await view.locator(".steps .count").innerText();
  if (kind !== "wait" || !/of 16$/.test(count)) fail(`the stepper is on ${kind}, ${count}, not wait of 16`);
  const roleKey = async () => {
    const key = await view.locator('[part="key"]').innerText();
    for (const role of ["probe drives", "target drives"]) if (!key.includes(role)) fail(`the key reads "${key}", without "${role}"`);
  };
  await roleKey();
  await still(page, page.locator("#view"), f("annotations"));

  // The annotation editor on a new annotation over a selected span, its id following its label.
  await page.getByRole("button", { name: "Edit annotations" }).click();
  const editor = page.locator("#editor");
  await editor.locator("#note-new").waitFor();
  await setWindow(view, 377_090_000, 377_150_000);
  await settled(view);
  await view.evaluate((v) => v.scrollIntoView({ block: "start" }));
  {
    const plotBox = await boxOf(view.locator(".plot"));
    const axisY = plotBox.y + plotBox.height - 8;
    await page.mouse.move(await xOf(view, 377_094_557), axisY);
    await page.mouse.down();
    await page.mouse.move(await xOf(view, 377_140_560), axisY, { steps: 10 });
    await page.mouse.up();
  }
  await editor.locator("#note-new").click();
  await editor.locator("#note-label").fill("The first read");
  const id = await editor.locator("#note-id").inputValue();
  if (id !== "the-first-read") fail(`a new annotation labelled "The first read" takes the id "${id}"`);
  for (const field of ["#note-channels-label", "#note-measure", "#note-paint"]) if ((await editor.locator(field).count()) !== 1) fail(`the annotation's form has no ${field}`);
  if (!(await editor.locator("#note-start").inputValue()) || !(await editor.locator("#note-end").inputValue())) fail("a new annotation over a selection has no start or end");
  await still(page, [editor.locator("#editor-title"), editor.locator("#note")], f("editor"), 12);

  // SWD decoded into tracks, zoomed in on the debug port's first read. The sidecar declares the
  // roles SWD paints, so the key names them.
  view = await openPage(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.locator("input.find").fill("swd");
  await dialog.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^SWD$/ }) }).click();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await decoded(view);
  await setWindow(view, 377_090_000, 377_145_000);
  await settled(view);
  await roleKey();
  await still(page, page.locator("#view"), f("tracks"));

  // The SWD track's dialog, from its name.
  await view.locator(".track-name > button.name").and(view.getByRole("button", { name: "SWD", exact: true })).click();
  await dialog.waitFor();
  for (const b of ["Reset", "Cancel", "Save"]) if ((await dialog.getByRole("button", { name: b, exact: true }).count()) !== 1) fail(`the track's dialog has no ${b}`);
  const said = await dialog.innerText();
  for (const word of ["swd decoder", "decode record", "decoded", "SWCLK", "SWDIO", "default"]) if (!said.includes(word)) fail(`the track's dialog doesn't say "${word}"`);
  await still(page, dialog, f("dialog"));
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();

  // ADIv5 added on SWD, and the panel's List: the analysis, the window, and the kinds.
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  await dialog.locator("input.find").fill("adiv5");
  await dialog.locator("[role=option]").filter({ hasText: /^ADIv5 on SWD$/ }).click();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await decoded(view);
  await view.locator(".panel-open").click();
  await view.getByRole("tab", { name: "List" }).click();
  const kinds = view.locator('[part~="panel"] button').filter({ hasText: /^(Kinds|Marked): / });
  await kinds.waitFor();
  if (!/^Kinds: (all \d+|\d+ of \d+)( ▾)?$/.test(await kinds.innerText())) fail(`the List's kinds button reads "${await kinds.innerText()}"`);
  const analyses = await view.locator('[part~="panel"] select').first().locator("option").allTextContents();
  if (analyses.join() !== "SWD,ADIv5") fail(`the List's first dropdown offers ${JSON.stringify(analyses)}, not SWD and ADIv5`);
  if ((await view.locator('[part~="panel"] select').nth(1).locator("option", { hasText: "the window" }).count()) !== 1) fail("the List's second dropdown offers no window to list");
  await page.waitForTimeout(500);
  await still(page, view.locator('[part~="panel"]'), f("list"));

  await persistenceViews(page, f);
}

/** The decoders (site/docs/decoders.md): a UART, an I2C bus and an SPI flash, decoded. */
async function decoders(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "decoders");
  mkdirSync(dir, { recursive: true });
  const f = (name: string) => join(dir, `${name}-${face}.webp`);
  await jtag(page, f);
  await uart(page, f);
  await i2c(page, f);
  await spi(page, f);
  await can(page, f);
}

/** The decoders' own recording `name`, of content id `id`, opened with `tables` as its decoders. */
async function ownRecording(page: Page, name: string, id: string, tables: string): Promise<Locator> {
  writeFileSync(join(scratch, `${name}.tickwave`), readFileSync(join(web, "..", "testdata", "decoders", `${name}.tickwave`)));
  writeFileSync(join(scratch, `${name}.annotations.toml`), `format = "tickwave-annotations/1.1"\nrecording = "${name}.tickwave"\nrecording_id = "${id}"\n\n${tables}`);
  const view = await openPage(page, `src=scratch/${name}.tickwave&annotations=scratch/${name}.annotations.toml`);
  await decoded(view);
  return view;
}

/** The view's window alone, with nothing selected and the panel away. */
async function windowOnly(page: Page, view: Locator, start: number, end: number, file: string): Promise<void> {
  await view.evaluate((v) => void ((v as unknown as { selectedItem: null }).selectedItem = null));
  if (await view.locator('[part~="panel"]').isVisible()) await view.locator(".panel-open").click();
  await setWindow(view, start, end);
  await settled(view);
  await still(page, page.locator("#view"), file);
}

/** JTAG (site/docs/decoders.md, "JTAG"): two TAPs, and an access through the one nearest TDO. */
async function jtag(page: Page, f: (name: string) => string): Promise<void> {
  const view = await ownRecording(page, "jtag-dap", JTAG_DAP_ID, `[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
label = "JTAG"
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI", TDO = "TDO" }
settings = { chain = [4, 6] }

[[decode]]
id = "jtag-dp"
decoder = "jtag-dp"
version = 1
label = "JTAG-DP"
inputs = { scans = { analysis = "jtag" } }
`);
  const read = await selected(view, "jtag-dp/transfer/186000");
  if (!read.includes("Read AP 0x0C: OK, 0x24770011")) fail(`the DP's read says "${read}"`);
  await windowOnly(page, view, 166_000, 283_000, f("jtag"));
}

/** CAN (site/docs/decoders.md, "CAN"): a frame an error flag ends, and the same frame sent again. */
async function can(page: Page, f: (name: string) => string): Promise<void> {
  const view = await ownRecording(page, "can", CAN_ID, `[[decode]]
id = "can"
decoder = "can"
version = 1
label = "CAN"
inputs = { RX = "CAN" }
`);
  await says(view, "can/fault/1078000", "stuff error");
  await says(view, "can/frame/1118000", "0x123 [5] 68 65 6C 6C 6F");
  await windowOnly(page, view, 1_050_000, 1_170_000, f("can"));
}

/** Stops unless a quote in the decoders' doc begins with `words`. */
function quoted(words: string): void {
  const doc = readFileSync(join(web, "..", "site", "docs", "decoders.md"), "utf8").replace(/\s+/g, " ");
  if (!doc.includes(`"${words}`)) fail(`the decoders' doc doesn't quote "${words}"`);
}

/** Selects the item `citation` names, and gives the panel's Selected tab as it reads it. */
async function selected(view: Locator, citation: string): Promise<string> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  await view.page().waitForFunction(([v, c]) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation === c, [await view.elementHandle(), citation] as const, { timeout: 10_000 });
  const panel = view.locator('[part~="panel"]');
  if (!(await panel.isVisible())) await view.locator(".panel-open").click();
  await settled(view);
  return (await panel.innerText()).replace(/\s+/g, " ");
}

/** Stops unless Selected says each of `words` of the item `citation` names, and the doc quotes it. */
async function says(view: Locator, citation: string, ...words: string[]): Promise<void> {
  const text = await selected(view, citation);
  for (const w of words) {
    if (!text.includes(w)) fail(`${citation} reads "${text}", without "${w}"`);
    quoted(w);
  }
}

/** A UART (site/docs/decoders.md, "UART"): both directions from their preset,
 * the messages the doc quotes, and the start of a capture that begins inside a byte. */
async function uart(page: Page, f: (name: string) => string): Promise<void> {
  writeFileSync(join(scratch, "uart.tickwave"), readFileSync(join(web, "fixtures", "uart.tickwave")));
  let view = await openPage(page, "src=scratch/uart.tickwave");
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.locator("input.find").fill("uart");
  const options = dialog.locator("[role=option]");
  await options.nth(2).waitFor({ state: "detached" });
  const offered = await options.locator(".label, .aside").allTextContents();
  if (offered.join("|") !== "UART|UART, both directions|2 decoders") fail(`"uart" offers ${JSON.stringify(offered)}`);
  await options.nth(1).click();
  for (const c of ["TX", "RX"]) if ((await dialog.getByRole("combobox", { name: `UART ${c}: line`, exact: true }).inputValue()) !== c) fail(`the preset's ${c} doesn't start on the channel ${c}`);
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await decoded(view);

  /** Changes the settings of UART `c` in its dialog. */
  const change = async (c: string, rate: string, measure: boolean): Promise<void> => {
    await view.locator(".track-name > button.name").and(view.getByRole("button", { name: `UART ${c}`, exact: true })).click();
    await dialog.waitFor();
    await dialog.getByLabel("Baud rate", { exact: true }).fill(rate);
    await dialog.getByLabel("Measure the baud rate", { exact: true }).setChecked(measure);
    await dialog.getByRole("button", { name: "Save", exact: true }).click();
    await dialog.waitFor({ state: "hidden" });
    await decoded(view);
  };
  await says(view, "uart-tx/rate/100000", "115,200 baud, given");
  await says(view, "uart-rx/framing/1673611", "Framing error");
  await change("TX", "112500", false);
  await says(view, "uart-tx/rate/100000", "112,500 baud, given; line runs at 115,200");
  // Measured, TX has bytes enough, and RX's few, one of them wrong, are too little.
  await change("TX", "115200", true);
  await says(view, "uart-tx/rate/100000", "115,200 baud, measured");
  await change("RX", "115200", true);
  await says(view, "uart-rx/rate/1500000", "No usable baud rate: bytes not decoded", "too little of the line comes before a gap or the recording's end to measure it");
  await change("TX", "115200", false);
  await change("RX", "115200", false);

  // Both lines at once, the wrong byte among them, with nothing selected and the panel away.
  await view.evaluate((v) => void ((v as unknown as { selectedItem: null }).selectedItem = null));
  await view.locator(".panel-open").click();
  await setWindow(view, 1_470_000, 2_330_000);
  await settled(view);
  await still(page, page.locator("#view"), f("uart"));

  // The decoders' own two lines, TX alone: the capture starts inside a byte, so its first bytes are
  // wrong, and all are marked until the line has idled.
  writeFileSync(join(scratch, "uart-midway.tickwave"), readFileSync(join(web, "..", "testdata", "decoders", "uart.tickwave")));
  writeFileSync(join(scratch, "uart-midway.annotations.toml"), `format = "tickwave-annotations/1.1"
recording = "uart-midway.tickwave"
recording_id = "${UART_LINES_ID}"

[view]
channels = ["TX"]

[[decode]]
id = "uart"
decoder = "uart"
version = 1
label = "UART"
inputs = { line = "TX" }
`);
  view = await openPage(page, "src=scratch/uart-midway.tickwave&annotations=scratch/uart-midway.annotations.toml");
  await decoded(view);
  const doubt = "may be a data bit";
  quoted(doubt);
  for (const [at, reads, marked] of [[30_383, "0xB1", true], [551_216, "0x81", true], [655_383, "0x73 's'", true], [1_263_022, "0x20 ' '", true], [1_523_438, "0x62 'b'", false]] as const) {
    const text = await selected(view, `uart/byte/${at}`);
    if (!text.includes(reads) || text.includes(doubt) !== marked) fail(`the byte at ${at} reads "${text}", not ${reads}, ${marked ? "marked" : "with its start known"}`);
  }
  await view.evaluate((v) => void ((v as unknown as { selectedItem: null }).selectedItem = null));
  await view.locator(".panel-open").click();
  await setWindow(view, 0, 1_900_000);
  await settled(view);
  await still(page, page.locator("#view"), f("uart-marked"));
}

/** An I2C bus (site/docs/decoders.md, "I2C"): a register's read as its two
 * transfers, the clock held in the second, then the notes on an address and on a byte. */
async function i2c(page: Page, f: (name: string) => string): Promise<void> {
  writeFileSync(join(scratch, "i2c.tickwave"), readFileSync(join(web, "fixtures", "i2c.tickwave")));
  const view = await openPage(page, "src=scratch/i2c.tickwave");
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.locator("input.find").fill("i2c");
  await dialog.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^I2C$/ }) }).click();
  for (const c of ["SCL", "SDA"]) if ((await dialog.getByRole("combobox", { name: `I2C: ${c}`, exact: true }).inputValue()) !== c) fail(`I2C's ${c} doesn't start on the channel ${c}`);
  const save = dialog.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await decoded(view);

  // What the doc says of the figures: the read's two transfers and its last byte, then the notes.
  await says(view, "i2c/transfer/577500", "Write 0x48, 1 byte", "ended by repeated START");
  await says(view, "i2c/transfer/626250", "Read 0x48, 2 bytes");
  await says(view, "i2c/byte/753750", "0x80, NACK");
  await says(view, "i2c/held/650000", "SCL held low");
  await says(view, "i2c/no-answer/800000", "No answer from 0x2C");
  await says(view, "i2c/refused/891250", "Byte refused");
  await says(view, "i2c/short-pulses/890600", "Short pulses ignored");
  const place = await selected(view, "i2c/byte/891250");
  if (!place.includes("0xEE, NACK") || !place.includes("place 2")) fail(`the byte refused reads "${place}"`);
  await view.getByRole("tab", { name: "Text", exact: true }).click();
  await view.locator('[part~="panel"]').getByText("\\x00hello from 0x50\\n").waitFor();
  await view.getByRole("tab", { name: "Selected", exact: true }).click();

  // With every edge counted, the short pulse is a clock.
  const pulses = async (time: string) => {
    await view.locator(".track-name > button.name").click();
    await dialog.getByLabel("Ignore pulses shorter than", { exact: true }).fill(time);
    await save.click();
    await dialog.waitFor({ state: "hidden" });
    await decoded(view);
  };
  await pulses("0 ns");
  const counted = await selected(view, "i2c/byte/890600");
  if (!counted.includes("0xF7, ACK")) fail(`with every edge counted, the byte refused reads "${counted}"`);
  await pulses("50 ns");

  // Each figure with nothing selected and the panel away.
  await view.evaluate((v) => void ((v as unknown as { selectedItem: null }).selectedItem = null));
  await view.locator(".panel-open").click();
  for (const [name, start, end] of [["i2c", 565_000, 790_000], ["i2c-notes", 790_000, 922_000]] as const) {
    await setWindow(view, start, end);
    await settled(view);
    await still(page, page.locator("#view"), f(name));
  }
}

/** An SPI flash (site/docs/decoders.md, "SPI"): the form on its four data
 * lines, its ID read, and a read on all four. */
async function spi(page: Page, f: (name: string) => string): Promise<void> {
  writeFileSync(join(scratch, "spi.tickwave"), readFileSync(join(web, "fixtures", "spi.tickwave")));
  const view = await openPage(page, "src=scratch/spi.tickwave");
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Add decoder…" }).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.locator("input.find").fill("spi");
  await dialog.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^SPI$/ }) }).click();
  const lines = dialog.getByRole("combobox", { name: "Data lines", exact: true });
  if ((await lines.inputValue()) !== "4") fail(`SPI's form starts on ${await lines.inputValue()} data lines, not 4`);
  await still(page, dialog, f("spi-form"));
  const save = dialog.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await decoded(view);

  await says(view, "spi/transaction/10000", "0x9F, 4 bytes");
  await says(view, "spi/mode/10000", "Mode 0, measured");
  await says(view, "spi/transaction/13700", "0x03, 22 bytes");
  await says(view, "spi/transaction/31800", "0xEB, 23 bytes");
  await view.locator(".track-name > button.name").click();
  await dialog.getByRole("combobox", { name: "Mode", exact: true }).selectOption("1");
  await save.click();
  await dialog.waitFor({ state: "hidden" });
  await decoded(view);
  await says(view, "spi/mode/10000", "Mode 1, given; the data fits mode 0");
  await view.locator(".track-name > button.name").click();
  await dialog.getByRole("combobox", { name: "Mode", exact: true }).selectOption("measured");
  await save.click();
  await dialog.waitFor({ state: "hidden" });
  await decoded(view);
  await view.getByRole("tab", { name: "Text", exact: true }).click();
  await view.locator('[part~="panel"]').getByRole("combobox", { name: "Analysis", exact: true }).selectOption({ label: "SPI, miso" });
  quoted("SPI, miso");
  await view.locator('[part~="panel"]').getByText("hello from flash\\n").waitFor();
  await view.getByRole("tab", { name: "Selected", exact: true }).click();

  await view.evaluate((v) => void ((v as unknown as { selectedItem: null }).selectedItem = null));
  await view.locator(".panel-open").click();
  for (const [name, start, end] of [["spi", 9_700, 15_600], ["spi-wide", 31_500, 35_000]] as const) {
    await setWindow(view, start, end);
    await settled(view);
    await still(page, page.locator("#view"), f(name));
  }
}

/** The viewer's persistence views (site/docs/viewer.md, "Persistence views"): the doc's table, in a
 * sidecar of the SWD example, chosen from the Open page's dropdown and zoomed into, as a clip; then
 * the whole window, folded, with the pointer reading a pixel. */
async function persistenceViews(page: Page, f: (name: string, ext?: string) => string): Promise<void> {
  const doc = readFileSync(join(web, "..", "site", "docs", "viewer.md"), "utf8");
  const table = /^## Persistence views$[\s\S]*?^```toml\n([\s\S]*?)^```$/m.exec(doc)?.[1];
  if (!table) fail("the viewer's doc has no table under Persistence views");
  const id = /^id = "([^"]+)"$/m.exec(table)?.[1];
  const label = /^label = "([^"]+)"$/m.exec(table)?.[1];
  if (!id || !label) fail("the viewer's table has no id or label");
  if (!doc.includes(`\`?persistence=${id}\``)) fail(`the viewer's doc doesn't give the link's ?persistence=${id}`);
  swdToScratch();
  writeFileSync(
    join(scratch, "persistence.annotations.toml"),
    `format = "tickwave-annotations/1.3"\nrecording = "identify-swd.tickwave"\nrecording_id = "${IDENTIFY_SWD_ID}"\n\n${table}`,
  );
  const view = await openPage(page, "src=scratch/identify-swd.tickwave&annotations=scratch/persistence.annotations.toml");
  await settled(view);
  const picker = page.getByLabel("Persistence view", { exact: true });
  await picker.waitFor();
  const options = await picker.locator("option").allTextContents();
  if (options.join("|") !== `None|${label}`) fail(`the Persistence view dropdown offers ${JSON.stringify(options)}`);
  const key = view.locator('[part="key"]');
  const complete = async () => {
    await page.waitForFunction((v) => /^share of [\d,]+ occurrences$/.test((v.shadowRoot!.querySelector('[part="key"]') as HTMLElement).innerText.trim()), await view.elementHandle(), { timeout: 30_000 });
    await settled(view);
  };

  // The table chosen from the dropdown, the view folding in the timeline's place, then a zoom in
  // about the rise at 0, which stretches what it showed and folds again.
  await page.evaluate(() => scrollTo(0, 0));
  await unfocus(page);
  await hintGone(page);
  const height = (await boxOf(view.locator(".plot"))).height;
  // The bar, which holds the dropdown, and the view under it.
  const region = async () => {
    const [b, v] = [await boxOf(page.locator(".bar:has(#bar-open)")), await boxOf(page.locator("#view"))];
    return { x: v.x, y: b.y, width: v.width, height: Math.min(v.y + v.height, VIEWPORT.height) - b.y };
  };
  await clip(page, region, f("persistence-open", "mp4"), async () => {
    const t = await boxOf(picker);
    await page.mouse.move(t.x - 40, t.y + 30, { steps: 1 });
    await page.mouse.move(t.x + t.width / 2, t.y + t.height / 2, { steps: 12 });
    await page.waitForTimeout(400);
    await picker.selectOption(id);
    await complete();
    await page.waitForTimeout(600);
    const plot = await boxOf(view.locator(".persistence"));
    // The rise at 0 lies a quarter of the way along the window, -500 ns to 1.5 µs, which starts
    // past the names column.
    const [x, y] = [plot.x + plot.width * 0.28, plot.y + plot.height * 0.4];
    await page.mouse.move(x, y, { steps: 16 });
    await page.keyboard.down("Control");
    for (let i = 0; i < 6; i++) {
      await page.mouse.wheel(0, -120);
      await page.waitForTimeout(60);
    }
    await page.keyboard.up("Control");
    await page.waitForTimeout(400);
    await complete();
    await page.mouse.move(x + 40, y + 200, { steps: 8 });
  });
  if ((await view.getAttribute("persistence")) !== id) fail(`choosing "${label}" sets the view's persistence to ${await view.getAttribute("persistence")}`);
  if ((await boxOf(view.locator(".plot"))).height !== height) fail("the plot's height changes as the persistence view takes the timeline's place");
  const shared = new URL((await page.locator("#share a").getAttribute("href"))!).searchParams.get("persistence");
  if (shared !== id) fail(`the link to share names persistence ${shared}`);

  // The whole window again, from the ⋯ menu, folded; the pointer on SWCLK's high level after its
  // usual fall, where only the occurrences whose next fall comes late pass.
  await view.locator('[part~="toolbar-menu-button"]').click();
  const fit = view.getByRole("menuitem", { name: "Fit the window around each occurrence" });
  await fit.waitFor();
  await fit.click();
  await complete();
  const said = await key.innerText();
  if (!/^share of [\d,]+ occurrences$/.test(said.trim())) fail(`the persistence view's key reads "${said}"`);
  if (!doc.includes(`"${said.trim()}"`)) fail(`the viewer's doc doesn't quote the key, "${said.trim()}"`);
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await unfocus(page);
  await hintGone(page);
  const reading = view.locator('.persistence [part="reading"]');
  const plot = await boxOf(view.locator(".persistence"));
  let read = "";
  for (let x = plot.x + plot.width * 0.55; x < plot.x + plot.width * 0.8 && !read; x += 4) {
    for (let y = plot.y + 4; y < plot.y + plot.height * 0.3; y += 2) {
      await page.mouse.move(x, y);
      await page.waitForTimeout(40);
      const text = (await reading.isVisible()) ? (await reading.innerText()).trim() : "";
      const share = /, ([\d.]+)\s%$/u.exec(text)?.[1];
      if (share && Number(share) > 2 && Number(share) < 50) {
        read = text;
        break;
      }
    }
  }
  if (!/^\+[\d.]+\s[µn]s from the anchor · [\d,]+ of [\d,]+ occurrences, [\d.]+\s%$/u.test(read)) fail(`no pixel on SWCLK past its fall reads as a share of the occurrences: "${read}"`);
  // The figure's alt text quotes it, with plain spaces.
  if (!doc.includes(`"${read.replace(/\s/gu, " ")}"`)) fail(`the viewer's doc doesn't quote the pointer's reading, "${read}"`);
  await page.waitForTimeout(400);
  await still(page, page.locator("#view"), f("persistence"), 0, true);
}

/** The converter (site/docs/converter.md): a Saleae export converted on the Open page, two of its
 * channels named and the third left out, then a channel moved by its grip and one trimmed by its
 * bar. */
async function converter(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "converter");
  mkdirSync(dir, { recursive: true });
  const f = (name: string, ext = "webp") => join(dir, `${name}-${face}.${ext}`);

  await page.goto(`${base}/open.html`);
  await page.locator("#folder").setInputFiles(join(web, "..", "testdata", "saleae", "identify-swd"));
  const view = page.locator("tickwave-view").first();
  await page.locator("#settings").waitFor();
  await page.waitForFunction((v) => (v as unknown as { summary: unknown }).summary !== null, await view.elementHandle());
  const sources = await page.locator("#channels tr[data-source]").evaluateAll((trs) => trs.map((t) => (t as HTMLElement).dataset.source));
  if (sources.join() !== "digital_3_0,digital_3_1,digital_3_2") fail(`the export lists ${JSON.stringify(sources)}`);
  const heads = await page.locator("#settings thead th").allTextContents();
  if (heads.join() !== "Take,In the capture,Name,Unit,Time") fail(`the channels' list's columns are ${JSON.stringify(heads)}`);
  if ((await page.locator("#take-all").innerText()).trim() !== "Take none") fail("the list has no Take none");

  // Two channels named, as the command line's --channel names them, and the third left out.
  await page.getByLabel("Name for digital_3_0").fill("SWCLK");
  await page.getByLabel("Name for digital_3_1").fill("SWDIO");
  await page.getByLabel("Take digital_3_2").uncheck();
  const names = await view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names);
  if (names.digital_3_0 !== "SWCLK" || names.digital_3_1 !== "SWDIO") fail(`the view names the channels ${JSON.stringify(names)} as they're typed`);
  await settled(view);
  await unfocus(page);
  await hintGone(page);
  // Wide enough for the list to stand beside the plot.
  await page.setViewportSize({ width: 960, height: 600 });
  await settled(view);
  await still(page, [page.locator(".bar:has(#bar-open)"), page.locator("#stage")], f("convert"));

  // SWDIO moved later by its grip, then SWCLK's start trimmed by its bar.
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await page.waitForTimeout(300);
  const around = async () => {
    const v = await boxOf(page.locator("#view"));
    return { x: v.x, y: v.y, width: v.width, height: Math.min(v.height, VIEWPORT.height - v.y) };
  };
  const drag = async (handle: Locator, by: number) => {
    const b = await boxOf(handle);
    const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
    await page.mouse.move(x - 40, y + 30, { steps: 1 });
    await page.mouse.move(x, y, { steps: 10 });
    await page.waitForTimeout(400);
    await page.mouse.down();
    await page.mouse.move(x + by, y, { steps: 30 });
    await page.mouse.up();
    await page.waitForTimeout(600);
  };
  await clip(page, around, f("shape", "mp4"), async () => {
    await drag(view.locator('.grip[aria-label^="Move SWDIO,"]'), 90);
    await drag(view.locator('.trim[aria-label="Start of what is kept of SWCLK"]'), 280);
    await page.mouse.move(5, 5, { steps: 8 });
    await page.waitForTimeout(600);
  });
  const moved = await page.getByLabel("Move digital_3_1 by").inputValue(), kept = await page.getByLabel("Keep digital_3_0 from").inputValue();
  if (!/^\d/.test(moved)) fail(`SWDIO's grip, dragged later, gives it a Time of "${moved}"`);
  if (!/^\d/.test(kept)) fail(`SWCLK's start bar, dragged in, gives it a Keep from of "${kept}"`);
}

/** A worked example (site/docs/worked-example.md): the published cJTAG recording opened at a
 * citation, with the doc's own sidecar; a setting changed, and the recording's settings taken back.
 * The recording isn't in the repository: give it, with a decode record current for the doc's
 * sidecar, as --worked-example=<file> (the doc's curl command fetches it), or put it in
 * fixtures-local/gcc-oscan1-probe-rs.tickwave. Without it, these figures are skipped. */
async function workedExample(page: Page, face: Face): Promise<void> {
  const given = process.argv.find((a) => a.startsWith("--worked-example="))?.slice("--worked-example=".length);
  const recording = given ?? join(web, "fixtures-local", "gcc-oscan1-probe-rs.tickwave");
  if (!existsSync(recording)) {
    console.log(`doc-figures: no ${recording}, so the worked example's figures are skipped`);
    return;
  }
  const dir = join(imgRoot, "worked-example");
  mkdirSync(dir, { recursive: true });
  const f = (name: string, ext = "webp") => join(dir, `${name}-${face}.${ext}`);

  // The sidecar the doc has the reader write, from the doc itself.
  const doc = readFileSync(join(web, "..", "site", "docs", "worked-example.md"), "utf8");
  const sidecar = /^## Write its sidecar$[\s\S]*?^```toml\n([\s\S]*?)^```$/m.exec(doc)?.[1];
  if (!sidecar) fail("the worked example has no sidecar under Write its sidecar");
  writeFileSync(join(scratch, "gcc-oscan1-probe-rs.annotations.toml"), sidecar);
  if (!existsSync(join(scratch, "gcc-oscan1-probe-rs.tickwave"))) symlinkSync(recording, join(scratch, "gcc-oscan1-probe-rs.tickwave"));

  // Opened at the frame the doc cites.
  const view = await openPage(page, "src=scratch/gcc-oscan1-probe-rs.tickwave&annotations=scratch/gcc-oscan1-probe-rs.annotations.toml&annotation=cjtag/frame/28412491163");
  const selected = () => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null);
  await page.waitForFunction((v) => (v as unknown as { selectedItem: unknown }).selectedItem !== null, await view.elementHandle(), { timeout: 30_000 });
  await settled(view);
  if ((await selected()) !== "cjtag/frame/28412491163") fail(`the view opens with ${await selected()} selected`);
  const { start, end } = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  if (Math.round(end - start) !== 192) fail(`the view opens ${end - start} ticks wide, not 192 ns`);
  const panel = view.locator('[part~="panel"]');
  const said = await panel.innerText();
  for (const quote of ["3 packets", "28.412491163 s for 128 ns"]) if (!said.replace(/\s+/g, " ").includes(quote)) fail(`the panel opens without "${quote}": ${JSON.stringify(said)}`);
  const line = view.locator('[part="record-line"]');
  if (await line.isVisible()) fail(`the view opens saying "${await line.innerText()}" over the plot`);
  await still(page, page.locator("#view"), f("opened"));

  // The cJTAG track's dialog: decoded from the record.
  const cjtagName = view.locator(".track-name > button.name").and(view.getByRole("button", { name: "cJTAG", exact: true }));
  await cjtagName.click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.waitFor();
  if (!(await dialog.innerText()).includes("From the recording's decode record.")) fail(`the cJTAG dialog says "${await dialog.innerText()}"`);
  const tdo = dialog.getByLabel("Least TDO element");
  if ((await tdo.inputValue()).replace(/\s/g, " ") !== "50 ns") fail(`Least TDO element reads "${await tdo.inputValue()}", not the sidecar's 50 ns`);
  await still(page, dialog, f("dialog"));

  // Least TDO element at 100 ns changes only who drives: the chain keeps the record's checkpoints,
  // so the window draws exact at once, and the pass from the start gives the counts.
  await tdo.fill("100 ns");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await line.waitFor();
  await settled(view);
  const checkFrame = async () => {
    if ((await selected()) !== "cjtag/frame/28412491163" || !(await panel.innerText()).includes("3 packets")) {
      fail("the panel lost the selected frame");
    }
  };
  await checkFrame();
  const why = (await view.evaluate((v) => (v as unknown as { decoders: { id: string; why: string | null }[] }).decoders)).find((d) => d.id === "cjtag")?.why;
  if (!why?.startsWith("decode record: checkpoints only, ")) fail(`after the change, cJTAG's result comes from "${why}"`);
  await cjtagName.click();
  await dialog.waitFor();
  const says = (await dialog.innerText()).replace(/\s+/g, " ");
  for (const quote of ["Its items from the decode record, its counts from the pass", "cjtag/tdo/28412491210 current, from the decode record"]) {
    if (!says.includes(quote)) fail(`after the change, the cJTAG dialog says "${says}"`);
  }
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await dialog.waitFor({ state: "hidden" });
  await page.waitForTimeout(300);
  const decoding = await line.innerText();
  if (!/^cJTAG: decoding from the start, \d+ %, as the decode record was made for other settings$/.test(decoding)) fail(`the line over the plot reads "${decoding}"`);
  await still(page, page.locator("#view"), f("changed"));

  // The same frame stays selected when the view returns to the record.
  await page.locator("#view").evaluate((e) => e.scrollIntoView({ block: "start" }));
  await view.locator('[part~="toolbar-menu-button"]').click();
  await view.getByRole("menuitem", { name: "Use the recording's settings" }).click();
  await line.waitFor({ state: "hidden" });
  await settled(view);
  await checkFrame();
  const apart = (await view.evaluate((v) => (v as unknown as { decoders: { id: string; from: string }[] }).decoders)).filter((d) => d.from !== "record");
  if (apart.length) fail(`back on the recording's settings, ${apart.map((d) => d.id).join(", ")} don't take the record whole`);
  // The whole view in the window, its ⋯ menu open over it.
  const foot = await page.locator("#view").evaluate((e) => e.getBoundingClientRect().bottom + scrollY);
  await page.setViewportSize({ width: VIEWPORT.width, height: Math.max(VIEWPORT.height, Math.ceil(foot) + 16) });
  await page.evaluate(() => scrollTo(0, 0));
  await page.waitForTimeout(300);
  await view.locator('[part~="toolbar-menu-button"]').click();
  const mine = view.getByRole("menuitem", { name: "Use my settings" });
  await mine.waitFor();
  await page.mouse.move(...(await (async () => { const b = await boxOf(mine); return [b.x + b.width / 2, b.y + b.height / 2] as const; })()));
  await page.waitForTimeout(400);
  await still(page, page.locator("#view"), f("restored"), 0, true);
  await page.keyboard.press("Escape");
  await page.setViewportSize(VIEWPORT);
}

/** Writes a page into the scratch folder that sets `body` as a doc's text, in the site's styles,
 * with the elements loaded, and returns its address. */
function docPage(name: string, body: string): string {
  writeFileSync(join(scratch, `${name}.html`), `<!doctype html><html lang="en"><meta charset="utf-8">
<link rel="stylesheet" href="/tokens.css"><link rel="stylesheet" href="/base.css"><link rel="stylesheet" href="/doc.css">
<link rel="stylesheet" href="/dist/tickwave.css"><script type="module" src="/dist/tickwave.js"></script>
<body><main style="padding: 32px 40px"><article class="doc" style="max-width: 720px">
${body}
</article><div style="height: 480px"></div></main></body></html>`);
  return `${base}/scratch/${name}.html`;
}

/** Copies the site's SWD example, its sidecar and the generated file it includes into the scratch
 * folder, for a page whose data names them beside itself. */
function swdToScratch(): void {
  for (const n of ["identify-swd.tickwave", "identify-swd.annotations.toml", "identify-swd.swd.jsonl"]) writeFileSync(join(scratch, n), readFileSync(join(site, "fixtures", n)));
}

/** The ```html block that follows `after` in a doc, as the doc gives it. */
function htmlAfter(doc: string, after: string): string {
  const text = readFileSync(join(web, "..", doc), "utf8");
  const at = text.indexOf(after);
  const block = at < 0 ? null : /```html\n([\s\S]*?)```/.exec(text.slice(at));
  if (!block) fail(`${doc} has no html block after "${after}"`);
  return block[1];
}

/** Opens `url` in a window tall enough to hold a figure whose page stays as the pointer left it:
 * `still` with `keep` takes what the window shows. */
async function openTall(page: Page, url: string): Promise<void> {
  await page.setViewportSize({ width: VIEWPORT.width, height: 1400 });
  await page.goto(url);
}

/** Waits for an element's `settled()`. */
function settledElement(l: Locator): Promise<void> {
  return l.evaluate((e) => (e as unknown as { settled(): Promise<void> }).settled());
}

/** Elements (web/README.md, "The elements"): a closed view's Download list, an inset with its
 * measure, its roles' key and Open, and a reference's line on its view's settings. */
async function elements(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "elements");
  mkdirSync(dir, { recursive: true });
  const f = (name: string) => join(dir, `${name}-${face}.webp`);

  // A closed view with its sidecar and `download`: Download ▾ lists the recording, then the
  // sidecar's hand-written file, then the file it includes.
  await openTall(page, docPage("download", `<tickwave-view id="v" src="/fixtures/identify-swd.tickwave" annotations="/fixtures/identify-swd.annotations.toml" download></tickwave-view>`));
  let view = page.locator("#v");
  await page.waitForFunction((v) => (v as unknown as { summary: unknown }).summary !== null, await view.elementHandle());
  const button = view.locator('[part~="download-menu-button"]');
  await button.waitFor();
  if ((await button.innerText()).trim() !== "Download ▾") fail(`the view's download button reads "${await button.innerText()}"`);
  if (!/^Download .+, or its annotations$/.test((await button.getAttribute("aria-label")) ?? "")) fail(`the download button is named "${await button.getAttribute("aria-label")}"`);
  await unfocus(page);
  await button.click();
  const links = view.locator('[part~="download-link"]');
  await links.nth(2).waitFor();
  const names = await links.allTextContents();
  const labels = await links.evaluateAll((as) => as.map((a) => a.getAttribute("aria-label") ?? ""));
  if (names.length !== 3 || !names[0].endsWith(".tickwave") || !names[1].endsWith(".toml") || !names[2].endsWith(".jsonl")) fail(`the download list holds ${JSON.stringify(names)}, not the recording, the hand-written file and the file it includes`);
  if (labels[0] !== `Download ${names[0]}` || !labels[2].startsWith(`Download ${names[2]}, from the annotations of `)) fail(`the download links are named ${JSON.stringify(labels)}`);
  await page.mouse.move(1, 1);
  await page.waitForTimeout(400);
  await still(page, [view, view.locator('[part~="download-menu"]')], f("download"), 12, true);

  // An inset that opens the recording on the Open page: its measure, its roles' key and Open.
  await page.goto(docPage("inset", `<tickwave-inset id="i" src="/fixtures/identify-swd.tickwave" annotations="/fixtures/identify-swd.annotations.toml" annotation="dpidr-read" href="/open.html" sweep="off"></tickwave-inset>`));
  const inset = page.locator("#i");
  await inset.locator('[part="measure"]').waitFor();
  await settledElement(inset);
  if ((await inset.locator('[part="label"]').innerText()) !== "Reading the debug port's ID register") fail(`the inset's label reads "${await inset.locator('[part="label"]').innerText()}"`);
  const measure = await inset.locator('[part="measure"]').innerText();
  if (measure.replace(/\s+/g, " ") !== "SWCLK 999.93 kHz mean of 45 periods") fail(`the inset's measure reads "${measure}"`);
  const key = await inset.locator('[part="key"]').innerText();
  for (const role of ["probe drives", "target drives"]) if (!key.includes(role)) fail(`the inset's key reads "${key}", without "${role}"`);
  if (!(await inset.locator('[part="open"]').isVisible()) || (await inset.locator('[part="open"]').innerText()).trim() !== "Open ›") fail("the inset with href has no Open");
  await still(page, inset, f("inset"), 12);

  // A reference to an SWD transfer, for a view whose SWD reads one turnaround cycle more than the
  // sidecar's table: its popover's line on where the item stands, and the button.
  writeFileSync(join(scratch, "decode.annotations.toml"), `format = "tickwave-annotations/1.1"
recording = "identify-swd.tickwave"
recording_id = "${IDENTIFY_SWD_ID}"

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
`);
  // The view comes first, so the popover opens under the text, clear of it.
  await openTall(page, docPage("differs", `<tickwave-view id="v" src="/fixtures/identify-swd.tickwave" annotations="/scratch/decode.annotations.toml" window="377.08 ms 377.15 ms" open></tickwave-view>
<p style="margin-top: 40px">The probe's <tickwave-ref id="r" for="v" annotation="swd/transfer/377095057">first read</tickwave-ref> asks for the debug port's ID.</p>`));
  view = page.locator("#v");
  await decoded(view);
  await view.locator(".track-name > button.name").and(view.getByRole("button", { name: "SWD", exact: true })).click();
  const dialog = view.locator("dialog.decoder-dialog");
  await dialog.getByLabel("Turnaround cycles").fill("2");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await dialog.waitFor({ state: "hidden" });
  await decoded(view);
  await unfocus(page);
  const ref = page.locator("#r");
  const phrase = await boxOf(ref);
  await page.mouse.move(phrase.x - 40, phrase.y + 30);
  await page.mouse.move(phrase.x + phrase.width / 2, phrase.y + phrase.height / 2, { steps: 10 });
  const popover = ref.locator('[part="popover"]');
  await popover.waitFor();
  const differs = ref.locator('[part="differs"]');
  await differs.waitFor();
  await page.waitForFunction((d) => /^In the view: \S/.test(d.querySelector(".state")?.textContent ?? ""), await differs.elementHandle(), { timeout: 30_000 });
  const stands = await differs.locator(".state").innerText();
  if (stands !== "In the view: current: Read DP 0x00: OK, 0x6BA02477") fail(`the reference's line reads "${stands}"`);
  const control = (await differs.locator("button .held > span:not(.widest)").innerText()).trim();
  if (control !== "Use the recording's settings") fail(`the reference's line offers "${control}"`);
  await settledElement(popover.locator("tickwave-inset"));
  await page.waitForTimeout(400);
  await still(page, [page.locator("article p").first(), popover], f("differs"), 12, true);
  await page.setViewportSize(VIEWPORT);
}

/** Charts (CHARTS.md): Figure 1 picked at 50 MHz with its table in step, a reference ringing two of
 * its points, and the evidence popover from a point that names a recording. */
async function charts(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "charts");
  mkdirSync(dir, { recursive: true });
  const f = (name: string) => join(dir, `${name}-${face}.webp`);
  writeFileSync(join(scratch, "figure1.chart.json"), readFileSync(join(web, "fixtures", "figure1.chart.json")));
  writeFileSync(join(scratch, "evidence.chart.json"), readFileSync(join(web, "fixtures", "evidence.chart.json")));
  swdToScratch();

  // Figure 1 and its table, as the doc's attributes and styles have them: a row of the settings,
  // then one for each series shown. Each cell names what it shows in data-ref, and gives a figure as
  // a readout writes it.
  const data = JSON.parse(readFileSync(join(web, "fixtures", "figure1.chart.json"), "utf8")) as { x: { values: string[] }; series: { id: string; short: string; hidden?: boolean; points: ({ value?: string; failed?: boolean; partial?: { value: string } } | null)[] }[] };
  const shown = data.series.filter((s) => !s.hidden);
  const grouped = (v: string) => v.replace(/^(\d+)(\d{3})(?=\.|$)/, "$1,$2");
  const cell = (p: (typeof shown)[number]["points"][number]) => (p?.value ? grouped(p.value) : p?.partial ? `${grouped(p.partial.value)} *` : p?.failed ? "failed" : "");
  const table = `<table id="figures"><caption>Figure 1's figures, in KiB/s.</caption>
<tr><th>MHz</th>${data.x.values.map((x) => `<td data-ref="@${x}">${x}</td>`).join("")}</tr>
${shown.map((s) => `<tr><th data-ref="${s.id}">${s.short}</th>${data.x.values.map((x, i) => `<td data-ref="${s.id}@${x}">${cell(s.points[i])}</td>`).join("")}</tr>`).join("\n")}
</table>`;
  const styles = htmlAfter("CHARTS.md", "The page styles them as it likes");
  const chart = `<script type="module" src="/dist/tickwave-chart.js"></script>
<figure><tickwave-chart id="figure-1" src="/scratch/figure1.chart.json" legend="above" end-labels table="figures" sweep="off"></tickwave-chart>
<figcaption>Figure 1. 4 KiB writes against the SWD clock asked for.</figcaption></figure>`;

  // A reader points at 50 MHz: the tooltip readout, and the table's cells at 50 MHz picked.
  await openTall(page, docPage("picked", `${styles}${chart}\n${table}`));
  let figure = page.locator("#figure-1");
  await figure.locator(".tw-pt").first().waitFor();
  await settledElement(figure);
  await unfocus(page);
  const at50 = await boxOf(figure.locator('.tw-series[data-series="clang"] .tw-pt').last());
  const plot = await boxOf(figure.locator("svg.tw-plot"));
  await page.mouse.move(at50.x - 80, plot.y + plot.height * 0.8);
  await page.mouse.move(at50.x + at50.width / 2, plot.y + plot.height * 0.6, { steps: 10 });
  await page.waitForTimeout(500);
  const readout = (await figure.locator(".tw-readout").first().innerText()).replace(/\s+/g, " ");
  if (!readout.includes("failed in 1 of 2 runs (744.6 KiB/s in the other), reads wrong")) fail(`the readout at 50 MHz reads "${readout}"`);
  const picked = await page.locator("#figures [data-picked]").evaluateAll((es) => es.map((e) => e.getAttribute("data-ref")));
  if (picked.join() !== ["@50", ...shown.map((s) => `${s.id}@50`)].join()) fail(`the table marks ${JSON.stringify(picked)} picked at 50 MHz`);
  await still(page, [figure, page.locator("#figures")], f("picked"), 12, true);

  // The doc's reference to two of Figure 1's points, pointed at: the chart's rings, the table's,
  // and the popover listing the points. The sentence comes last, so the popover opens under it,
  // clear of the chart and the table.
  const sentence = htmlAfter("CHARTS.md", "### References to points");
  await openTall(page, docPage("ringed", `${styles}${chart}\n${table}\n<p id="s" style="margin-top: 32px">${sentence.trim()}</p>`));
  figure = page.locator("#figure-1");
  await figure.locator(".tw-pt").first().waitFor();
  await settledElement(figure);
  await unfocus(page);
  const ref = page.locator("tickwave-ref");
  const phrase = await boxOf(ref);
  await page.mouse.move(phrase.x - 40, phrase.y + 30);
  await page.mouse.move(phrase.x + phrase.width / 2, phrase.y + phrase.height / 2, { steps: 10 });
  const popover = ref.locator('[part="popover"]');
  await popover.waitFor();
  await page.waitForTimeout(500);
  const listed = (await popover.innerText()).replace(/\s+/g, " ");
  for (const quote of ["20 MHz", "50 MHz", "Verge", "2,257.8", "NXP", "666.7"]) if (!listed.includes(quote)) fail(`the reference's popover lists "${listed}", without "${quote}"`);
  const ringed = await page.locator("#figures [data-ringed]").evaluateAll((es) => es.map((e) => e.getAttribute("data-ref")).sort());
  if (ringed.join() !== "clang@50,stock@20") fail(`the table rings ${JSON.stringify(ringed)}`);
  if ((await figure.locator(".tw-rings > *").count()) < 2) fail("the chart rings fewer than the two points cited");
  await clearOf(popover, figure, page.locator("#figures"));
  await still(page, [figure, page.locator("#figures"), page.locator("#s"), popover], f("ringed"), 12, true);

  // A point that names a recording: the pointer rests on it, and its popover opens with the series
  // and an inset of its annotation.
  await openTall(page, docPage("evidence", `<script type="module" src="/dist/tickwave-chart.js"></script>
<figure><tickwave-chart id="e" src="/scratch/evidence.chart.json" sweep="off"></tickwave-chart></figure>`));
  figure = page.locator("#e");
  await figure.locator(".tw-pt").first().waitFor();
  await settledElement(figure);
  await unfocus(page);
  const last = await boxOf(figure.locator('.tw-series[data-series="a"] .tw-pt').last());
  await page.mouse.move(last.x - 60, last.y + 40);
  await page.mouse.move(last.x + last.width / 2, last.y + last.height / 2, { steps: 10 });
  const pop = figure.locator(".tw-pop");
  await pop.locator("tickwave-inset").waitFor({ timeout: 10_000 });
  await settledElement(pop.locator("tickwave-inset"));
  await page.waitForTimeout(400);
  const head = (await figure.locator(".tw-pop-head").innerText()).trim();
  if (!head.includes("Series A")) fail(`the evidence popover's first line reads "${head}"`);
  const label = await pop.locator("tickwave-inset").locator('[part="label"]').innerText();
  const tip = (await figure.locator(".tw-readout").first().innerText()).replace(/\s+/g, " ").trim();
  if (tip !== "3 A 200.0 kHz") fail(`the readout at the third point reads "${tip}"`);
  if (label !== "Reading the debug port's ID register") fail(`the evidence popover's inset is of "${label}"`);
  await clearOf(pop, figure.locator("svg.tw-plot"));
  await still(page, [figure, pop], f("evidence"), 12, true);
  await page.setViewportSize(VIEWPORT);
}

/** The README's introduction: a page citing a capture, the whole capture a click away in a closed
 * view, and under it a sentence whose reference has its inset open. The sentence comes last, so the
 * popover opens under it, clear of the view. */
async function readme(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "readme");
  mkdirSync(dir, { recursive: true });
  const f = (name: string) => join(dir, `${name}-${face}.webp`);
  await openTall(page, docPage("cites", `<tickwave-view id="capture" src="/fixtures/identify-swd.tickwave" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view>
<p id="s" style="margin-top: 32px">The probe's <tickwave-ref id="r" for="capture" annotation="dpidr-read">first read</tickwave-ref> asks for the debug port's ID.</p>`));
  const view = page.locator("#capture");
  await page.waitForFunction((v) => (v as unknown as { summary: unknown }).summary !== null, await view.elementHandle());
  await unfocus(page);
  const ref = page.locator("#r");
  const phrase = await boxOf(ref);
  await page.mouse.move(phrase.x - 40, phrase.y + 30);
  await page.mouse.move(phrase.x + phrase.width / 2, phrase.y + phrase.height / 2, { steps: 10 });
  const popover = ref.locator('[part="popover"]');
  const inset = popover.locator("tickwave-inset");
  await inset.waitFor();
  await settledElement(inset);
  await page.waitForTimeout(400);
  if ((await inset.locator('[part="label"]').innerText()) !== "Reading the debug port's ID register") fail(`the reference's inset is of "${await inset.locator('[part="label"]').innerText()}"`);
  if ((await view.evaluate((v) => (v as unknown as { open: boolean }).open)) || (await view.locator('[part~="open-button"]').innerText()).trim() !== "Open") fail("the view over the text isn't closed with its Open button");
  await clearOf(popover, view);
  await still(page, [view, page.locator("#s"), popover], f("cites"), 12, true);
  await page.setViewportSize(VIEWPORT);
}

/** Rendering a figure (site/docs/render.md): `tickwave render`'s own PNGs of the fixtures, at the
 * docs' column width and SCALE, in the face's colours, kept as lossless WebP as the other figures
 * are, so their pixels are the PNG's: the overlaid rails and load whole; one SWD transfer by its
 * citation, as an inset shows it; the whole SWD fixture, each box's label the fullest that fits;
 * and the doc's persistence view of the SWD example. Each is drawn as an SVG too, whose text holds
 * what the doc quotes. They need the converter built (target/release/tickwave), and are skipped
 * without it. */
async function renderFigures(_page: Page, face: Face): Promise<void> {
  const repo = join(web, "..");
  const cli = join(repo, "target", "release", "tickwave");
  if (!existsSync(cli)) {
    console.log(`doc-figures: no ${cli}, so the render page's figures are skipped`);
    return;
  }
  const dir = join(imgRoot, "render");
  mkdirSync(dir, { recursive: true });
  const swd = ["testdata/decoders/swd-wait-runs.tickwave", "--sidecar", "crates/render/tests/sidecars/swd-wait-runs.annotations.toml"];
  // The doc's sidecar of the SWD example, as it stands there.
  const doc = readFileSync(join(repo, "site", "docs", "render.md"), "utf8");
  const sidecar = /^## Persistence views$[\s\S]*?^```toml\n([\s\S]*?)^```$/m.exec(doc)?.[1];
  if (!sidecar) fail("the render doc has no sidecar under Persistence views");
  const target = join(scratch, "target.annotations.toml");
  writeFileSync(target, sidecar);
  const figures: { name: string; args: string[]; quotes: string[] }[] = [
    { name: "rails", args: ["web/fixtures/overlaid.tickwave", "--sidecar", "web/fixtures/overlaid.annotations.toml"], quotes: ["The load is on", "Rails", "V5", "V3", "V1", "6 V", "1 V", "I / P", "150 mA", "400 mW", "EN"] },
    { name: "transfer", args: [...swd, "--annotation", "swd/transfer/23510"], quotes: ["Read AP 0x0C: OK, 0x24770011", "Request", "OK", "Data and parity", "0x9F"] },
    { name: "whole", args: swd, quotes: ["Read AP 0x0C: 40 WAIT in 600 µs, then OK", "AP", "DP", "WAIT runs", "bits"] },
    { name: "lengths", args: ["testdata/look/relay.tickwave", "--lengths", "LOG"], quotes: ["LOG", "lengths", "RELAY", "FAN", "1 µs", "10 µs", "100 µs", "1 ms", "20 ms", "120 ms"] },
    { name: "target", args: ["web/fixtures/identify-swd.tickwave", "--sidecar", target, "--persistence", "target"], quotes: ["SWCLK", "SWDIO", "share of 4,716 occurrences", "−100 ns", "0 ns", "700 ns"] },
  ];
  // A figure and its unit are joined by a no-break space, which the quotes write as a space.
  const unescape = (s: string) => s.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&").replace(/ /g, " ");
  for (const { name, args, quotes } of figures) {
    const width = ["--width", "720"];
    const svg = join(scratch, `${name}.svg`);
    execFileSync(cli, ["render", ...args, ...width, "-o", svg], { cwd: repo, stdio: ["ignore", "ignore", "pipe"] });
    const texts = [...readFileSync(svg, "utf8").matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => unescape(m[1]));
    for (const q of quotes) if (!texts.includes(q)) fail(`tickwave render's ${name} draws no "${q}": ${JSON.stringify(texts)}`);
    if (check || pass === "clips") continue;
    const png = join(scratch, `${name}.png`);
    execFileSync(cli, ["render", ...args, ...width, "--scale", String(SCALE), "--face", face, "-o", png], { cwd: repo, stdio: ["ignore", "ignore", "pipe"] });
    execFileSync("ffmpeg", ["-v", "error", "-y", "-i", png, "-c:v", "libwebp", "-lossless", "1", "-compression_level", "6", join(dir, `${name}-${face}.webp`)]);
  }
}

/** How it works (site/docs/how-it-works.md): its interactive figures, each where it says most
 * without being touched. GitHub shows them, and so does a page that runs no script, so the controls
 * and what they do are left out. */
async function howItWorks(page: Page, face: Face): Promise<void> {
  const dir = join(imgRoot, "how-it-works");
  mkdirSync(dir, { recursive: true });
  // Each animation at its end: the pass has reached the recording's.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${base}/docs/how-it-works.html`);
  await page.evaluate(() => document.fonts.ready);
  await page.addStyleTag({ content: ".explorer :is(.controls, figcaption) { display: none !important; } .explorer .why { min-height: 0 !important; }" });
  // Each starts as the reader comes to it.
  for (const f of await page.locator("[data-figure]").all()) {
    await f.scrollIntoViewIfNeeded();
    await f.and(page.locator("[data-ready]")).waitFor();
  }
  /** The figure, and what it reads there, which the doc quotes. */
  const figure = async (name: string, act: (f: Locator) => Promise<void>, quotes: string[]) => {
    const f = page.locator(`[data-figure="${name}"]`);
    await act(f);
    const text = (await f.innerText()).replace(/\s+/g, " ");
    for (const q of quotes) if (!text.includes(q)) fail(`the figure ${name} doesn't say "${q}": ${text}`);
    await still(page, f, join(dir, `${name}-${face}.webp`));
  };
  await figure("drawing", async () => {}, ["29.5 s", "200,733,032"]);
  await figure("fetching", async (f) => {
    const view = f.locator("canvas");
    await view.focus();
    for (let i = 0; i < 6; i++) await view.press("+");
    // Its requests land over the simulated link.
    await page.waitForTimeout(2000);
  }, ["The whole file would take 10.7 s"]);
  await figure("stack", (f) => f.locator("input").evaluate((e: HTMLInputElement) => {
    e.value = String(Math.round(0.8 * Number(e.max)));
    e.dispatchEvent(new Event("input"));
  }), ["No address was on the wire"]);
  await figure("jump", async () => {}, ["Exact."]);
}

/** Each page's figures, by its name under site/docs/img. Name pages after the script's arguments to
 * take only theirs. */
const PAGES: Record<string, (page: Page, face: Face) => Promise<void>> = { "getting-started": gettingStarted, viewer, decoders, converter, "worked-example": workedExample, render: renderFigures, elements, charts, readme, "how-it-works": howItWorks };
/** Pages whose figures are all stills, which the clips' pass skips: its recorder holds the window
 * at VIEWPORT, so a page laid out for a taller one opens its popovers elsewhere. */
const STILLS_ONLY = new Set(["decoders", "render", "elements", "charts", "readme", "how-it-works"]);
const only = process.argv.slice(2).filter((a) => !a.startsWith("--"));
for (const name of only) if (!(name in PAGES)) fail(`no page ${name}: the pages are ${Object.keys(PAGES).join(", ")}`);

const browser = await chromium.launch();
try {
  for (const p of check ? (["stills"] as const) : (["stills", "clips"] as const)) {
    pass = p;
    const scale = pass === "stills" ? SCALE : CLIP_SCALE;
    for (const [name, take] of Object.entries(PAGES)) {
      if (only.length && !only.includes(name)) continue;
      if (pass === "clips" && STILLS_ONLY.has(name)) continue;
      for (const face of FACES) {
        const context = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: scale, colorScheme: face === "night" ? "dark" : "light", reducedMotion: "no-preference" });
        // Nothing past this machine: a figure shows what the built site does on its own.
        await context.route((url) => url.hostname !== "127.0.0.1", (route) => route.abort());
        const page = await context.newPage();
        if (pass === "clips") {
          recorder = await context.newCDPSession(page);
          await recorder.send("Emulation.setDeviceMetricsOverride", { ...VIEWPORT, deviceScaleFactor: CLIP_SCALE, mobile: false });
        }
        await drawPointer(page);
        page.on("pageerror", (e) => console.error(`page error: ${e.message}`));
        await take(page, face);
        await ratiosHold(page);
        recorder = null;
        await context.close();
        console.log(`doc-figures: ${name}, ${face}, ${pass}${check ? " (checked)" : ""}`);
      }
    }
  }
} finally {
  await browser.close();
  server.close();
  rmSync(scratch, { recursive: true, force: true });
}
