// tickwave's site, built into dist/site/ and served under that subpath, as Pages will serve it under
// /tickwave/. Expected values come from the converter's own report or by hand, not from the site.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { about, another, refused, entry as inName, facts, factsSay, linkOf, sendFile, sending } from "./corner.ts";
import { notesBeside } from "./lists.ts";
import { fromPageMenu } from "./menus.ts";
import { addNote } from "./note.ts";
import { unfold } from "./rows.ts";
import { entry, noted, openList, rows, shelf } from "./shelf.ts";
import { crc32 } from "node:zlib";

const SITE = "/dist/site/";
const IDENTIFY_ID = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
/** How many notes its sidecar has, with the file it includes. */
const IDENTIFY_NOTES = "695";

async function viewReady(page: Page): Promise<void> {
  await page.locator("tickwave-view").evaluate(
    (v) => new Promise<void>((resolve) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? resolve() : v.addEventListener("tickwave-ready", () => resolve(), { once: true }))),
  );
}

/** A zip archive of one stored file. */
function zipped(name: string, data: Buffer): Buffer {
  // What a file's own header and its line in the directory both have, from the version needed on.
  const about = Buffer.alloc(26);
  about.writeUInt16LE(20, 0);
  about.writeUInt32LE(crc32(data), 10);
  about.writeUInt32LE(data.length, 14);
  about.writeUInt32LE(data.length, 18);
  about.writeUInt16LE(name.length, 22);
  const file = Buffer.concat([Buffer.from("PK\x03\x04"), about, Buffer.from(name), data]);
  // Made by version 2.0; no comment, disk 0, no attributes, and the file at 0.
  const line = Buffer.concat([Buffer.from("PK\x01\x02\x14\0"), about, Buffer.alloc(14), Buffer.from(name)]);
  const end = Buffer.alloc(22);
  end.write("PK\x05\x06");
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(line.length, 12);
  end.writeUInt32LE(file.length, 16);
  return Buffer.concat([file, line, end]);
}

test.describe("the project's header", () => {
  test("puts tickwave's pages beside its name among the project's places, and marks where the reader is", async ({ page }) => {
    const places = page.getByRole("navigation", { name: "Escapement Project" });
    const link = (name: string) => places.getByRole("link", { name, exact: true });
    // The group's rule has a heavier stretch under the page shown, or the place it sits inside.
    const segment = (name: string) => link(name).evaluate((a) => getComputedStyle(a, "::after").borderTopWidth);
    await page.goto(`${SITE}docs/format.html`);
    await expect(places.getByRole("link")).toHaveText(["Verge", "tickwave", "Open", "Docs", "Source"]);
    await expect(link("Verge")).toHaveAttribute("href", "https://escapement-project.github.io/verge/");
    await expect(link("tickwave")).toHaveAttribute("href", "../index.html");
    // A doc sits inside tickwave and its docs.
    await expect(link("tickwave")).toHaveAttribute("aria-current", "true");
    // Docs shows as "Docs", and its accessible name says whose.
    await expect(link("tickwave docs")).toHaveText("Docs");
    await expect(link("tickwave docs")).toHaveAttribute("aria-current", "true");
    await expect(places.locator("[aria-current]")).toHaveCount(2);
    expect(await segment("tickwave docs")).toBe("3px");
    expect(await segment("tickwave")).not.toBe("3px");
    // The overview is tickwave's main page: the name is the page.
    await page.goto(`${SITE}index.html`);
    await expect(link("tickwave")).toHaveAttribute("aria-current", "page");
    await expect(places.locator("[aria-current]")).toHaveCount(1);
    expect(await segment("tickwave")).toBe("3px");
    await page.goto(`${SITE}open.html`);
    await expect(link("Open")).toHaveAttribute("aria-current", "page");
    await expect(link("tickwave")).toHaveAttribute("aria-current", "true");
    expect(await segment("Open")).toBe("3px");
    await page.goto(`${SITE}docs/index.html`);
    await expect(link("tickwave docs")).toHaveAttribute("aria-current", "page");
    await expect(page.locator("footer")).toContainText("tickwave is free software under the MIT or Apache-2.0 licence.");
  });

  test("the switch turns the face, and the next page keeps it", async ({ page }) => {
    await page.emulateMedia({ colorScheme: "light" });
    await page.goto(`${SITE}open.html`);
    const faces = page.getByRole("switch", { name: "Night face" });
    await expect(faces).toHaveAttribute("aria-checked", "false");
    await faces.click();
    await expect(faces).toHaveAttribute("aria-checked", "true");
    // The face changes under the switch's cover, a moment after the click.
    await expect.poll(() => page.evaluate(() => [document.documentElement.dataset.face, getComputedStyle(document.documentElement).colorScheme, localStorage.getItem("face")])).toEqual(["night", "dark", "night"]);
    await page.getByRole("navigation", { name: "Escapement Project" }).getByRole("link", { name: "tickwave", exact: true }).click();
    await expect(page).toHaveURL(/index\.html$/);
    await expect(page.getByRole("switch", { name: "Night face" })).toHaveAttribute("aria-checked", "true");
    expect(await page.evaluate(() => document.documentElement.dataset.face)).toBe("night");
  });

  test("on a phone, the header scrolls away, and comes back on the reader's way up without moving the page", async ({ page }) => {
    await page.setViewportSize({ width: 360, height: 700 });
    await page.goto(`${SITE}docs/format.html`);
    const places = page.getByRole("navigation", { name: "Escapement Project" });
    await expect(places.getByRole("link", { name: "Docs" })).toBeVisible();
    const at = () => page.evaluate(() => ({ top: document.querySelector("header")!.getBoundingClientRect().top, bottom: document.querySelector("header")!.getBoundingClientRect().bottom, main: document.querySelector("main")!.getBoundingClientRect().top + scrollY }));
    // Each scroll its own event: two in one frame would read as one jump.
    const to = (y: number) => page.evaluate((y) => new Promise((r) => { scrollTo({ top: y, behavior: "instant" }); requestAnimationFrame(() => requestAnimationFrame(r)); }), y);
    const start = await at();
    await to(1200);
    await expect.poll(async () => (await at()).bottom).toBeLessThanOrEqual(0);
    // A scroll up the reader did not make, as the browser's own to hold a section in place, leaves it
    // away; the reader's own brings it back.
    await to(1000);
    await page.waitForTimeout(200);
    expect((await at()).bottom).toBeLessThanOrEqual(0);
    await page.mouse.move(180, 400);
    await page.mouse.wheel(0, -200);
    await expect.poll(async () => (await at()).top).toBe(0);
    await expect(places.getByRole("link", { name: "Docs" })).toBeVisible();
    expect((await at()).main).toBeCloseTo(start.main, 2);
    await to(1600);
    await expect.poll(async () => (await at()).bottom).toBeLessThanOrEqual(0);
    expect((await at()).main).toBeCloseTo(start.main, 2);
  });
});

test.describe("the viewer", () => {
  test("opens a recording and its sidecar from ?src= and ?annotations=", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`);
    const f = await facts(page);
    expect(f).toMatchObject({ Recording: "identify-swd.tickwave", "Content id": IDENTIFY_ID });
    await viewReady(page);
    await expect(noted(page.locator("tickwave-view"))).toHaveText(IDENTIFY_NOTES);
    expect(await linkOf(page)).toMatch(/\?src=fixtures%2Fidentify-swd\.tickwave&annotations=/);
    await expect(page.locator("#problem")).toBeHidden();
  });

  test("Send's link opens the stretch on screen, and names none where the view stands as it opened", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    const shown = () => view.evaluate(async (v) => {
      const w = v as unknown as { settled(): Promise<void>; window: { start: number; end: number } };
      await w.settled();
      return `${Math.round(w.window.start)} ${Math.round(w.window.end)}`;
    });
    const link = page.locator("#share");
    const named = async () => new URL((await link.getAttribute("href"))!).searchParams.get("window");
    await sending(page);
    await expect(link).toBeVisible();
    expect(await named()).toBeNull();
    await page.keyboard.press("Escape");
    await expect(link).toBeHidden();
    await openList(view, "notes");
    await rows(view).nth(3).click();
    const stretch = await shown();
    await sending(page);
    await expect(link).toBeVisible();
    await expect.poll(named).toBe(stretch);
    await page.goto((await link.getAttribute("href"))!);
    await viewReady(page);
    expect(await shown()).toBe(stretch);
  });

  test("Send's link names A and B as they stand, and an address with them opens with them placed, A alone too and by times", async ({ page }) => {
    const opened = async (query: string) => {
      await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave${query}`);
      await viewReady(page);
      await page.locator("tickwave-view").evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    };
    const view = page.locator("tickwave-view");
    type Marked = { cursors: { a: number | null; b: number | null } | null };
    const placed = () => view.evaluate((v) => (v as unknown as Marked).cursors);
    const place = (to: Marked["cursors"]) => view.evaluate((v, to) => void ((v as unknown as Marked).cursors = to), to);
    const named = async () => new URL(await linkOf(page)).searchParams.get("cursors");
    await opened("");
    expect(await named()).toBeNull();
    // B before A, which stays so.
    await place({ a: 377_130_000, b: 377_105_000 });
    expect(await named()).toBe("377130000 377105000");
    await page.goto(await linkOf(page));
    await viewReady(page);
    await expect.poll(placed).toEqual({ a: 377_130_000, b: 377_105_000 });
    // The page's own address keeps those it came with, and the link has what there is now, open too.
    await sending(page);
    await place({ a: 377_120_000, b: null });
    const link = page.locator("#share");
    await expect(link).toHaveAttribute("href", /&cursors=377120000$/);
    expect(new URL(page.url()).searchParams.get("cursors")).toBe("377130000 377105000");
    await place(null);
    await expect(link).not.toHaveAttribute("href", /cursors/);

    await opened("&cursors=377.1ms+377130000");
    await expect.poll(placed).toEqual({ a: 377_100_000, b: 377_130_000 });
    await opened("&cursors=377.1ms");
    await expect.poll(placed).toEqual({ a: 377_100_000, b: null });
    await expect(page.locator("#problem")).toBeHidden();
    await opened("&cursors=here");
    await expect(page.locator("#problem")).toContainText('cursors="here" isn\'t read');
    expect(await placed()).toEqual({ a: null, b: null });
  });

  test("the plain wheel zooms the plot and an analog scale with no click first, and over the other channels' names it scrolls the rows", async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 360 });
    await page.goto(`${SITE}open.html?src=fixtures/session50-cut.tickwave`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    const span = () => view.evaluate((v) => { const w = (v as unknown as { window: { start: number; end: number } }).window; return w.end - w.start; });
    const label = () => view.locator(".plot > .scale").first().getAttribute("aria-label");
    await view.locator(".plot").scrollIntoViewIfNeeded();
    const box = (await view.locator(".plot").boundingBox())!;
    const scrolled = () => view.locator(".scroll").evaluate((s) => s.scrollTop);
    const at = await scrolled();
    const [whole, range] = [await span(), await label()];
    await page.mouse.move(box.x + box.width * 0.7, box.y + 40);
    await page.mouse.wheel(0, -300);
    await expect.poll(span).toBeLessThan(whole);
    expect(await label()).toBe(range);
    const zoomed = await span();
    const scale = (await view.locator(".plot > .scale").first().boundingBox())!;
    await page.mouse.move(scale.x + scale.width / 2, scale.y + scale.height / 2);
    await page.mouse.wheel(0, -300);
    await expect.poll(label).not.toBe(range);
    expect(await span()).toBe(zoomed);
    expect(await scrolled()).toBe(at);
    const last = (await view.locator(".plot > .scale").last().boundingBox())!;
    await page.mouse.move(box.x + 6, last.y + last.height + 12);
    await page.mouse.wheel(0, 200);
    await expect.poll(scrolled).toBeGreaterThan(at);
    expect(await span()).toBe(zoomed);
    // Nothing said a click comes first. The plot has the focus here, so the hint may say its keys.
    await expect(view.locator(".hint")).not.toContainText("Click the plot");
  });

  test("the foot goes to the recording's persistence views and back to the timeline, which one a dropdown over the plot while they show", async ({ page }) => {
    // The page's controls, the view's own aside.
    const controls = () => page.locator("main").evaluate((s) => [...s.querySelectorAll("button, input, select, textarea, a[href], summary")].filter((e) => (e as HTMLElement).checkVisibility()).length);
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    // A sidecar without tables: the entry is there, to set the first one up, and counts none.
    await expect(entry(view, "notes")).toBeVisible();
    await expect(entry(view, "persistence")).toHaveText("persistence");
    const without = await controls();

    await page.goto(`${SITE}open.html?src=${encodeURIComponent("/fixtures/persistence-analog.bundle.tickwave")}`);
    await viewReady(page);
    const table = view.getByLabel("Which persistence view", { exact: true });
    const fold = entry(view, "persistence");
    await expect(fold).toHaveAttribute("aria-pressed", "false");
    await expect(table).toBeHidden();
    // The page has no control for them.
    expect(await controls()).toBe(without);
    await fold.click();
    await expect(view).toHaveAttribute("persistence", "rails");
    await expect(fold).toHaveAttribute("aria-pressed", "true");
    await expect(view.locator(".persistence")).toBeVisible();
    await expect(table.locator("option")).toHaveText(["EN rises", "The load"]);
    await table.selectOption({ label: "The load" });
    await expect(view).toHaveAttribute("persistence", "load");
    await fold.click();
    await expect(view).not.toHaveAttribute("persistence");
    await expect(view.locator(".persistence")).toHaveCount(0);
    // Pressed again, it goes to the one last shown.
    await fold.click();
    await expect(view).toHaveAttribute("persistence", "load");
    await expect(page.locator("#problem")).toBeHidden();
  });

  test("the page's link names the persistence view the dropdown shows, and opening the link shows it", async ({ page }) => {
    const src = encodeURIComponent("/fixtures/persistence-analog.bundle.tickwave");
    const view = page.locator("tickwave-view");
    const table = view.getByLabel("Which persistence view", { exact: true });
    const fold = entry(view, "persistence");
    const link = async () => new URL(await linkOf(page)).searchParams.get("persistence");
    await page.goto(`${SITE}open.html?src=${src}&persistence=load`);
    await viewReady(page);
    await expect(view).toHaveAttribute("persistence", "load");
    await expect(table).toHaveValue("load");
    expect(await link()).toBe("load");
    await table.selectOption({ label: "EN rises" });
    expect(await link()).toBe("rails");
    expect(new URL(page.url()).searchParams.get("persistence")).toBe("rails");

    await page.goto(await linkOf(page));
    await viewReady(page);
    await expect(view).toHaveAttribute("persistence", "rails");
    await expect(table).toHaveValue("rails");
    await expect(view.locator(".persistence")).toBeVisible();
    await fold.click();
    expect(await link()).toBeNull();
    expect(new URL(page.url()).searchParams.has("persistence")).toBe(false);

    // A table the sidecar doesn't have: the timeline, and a link naming none.
    // The page and the view still say the recording has no table of that name.
    await page.goto(`${SITE}open.html?src=${src}&persistence=nope`);
    await viewReady(page);
    await expect(fold).toHaveAttribute("aria-pressed", "false");
    await expect.poll(link).toBeNull();
    await expect(view.locator(".persistence")).toHaveCount(0);
    const why = 'persistence "nope": the sidecar has no [[persistence]] table "nope"';
    await expect(page.locator("#problem")).toContainText(why);
    await expect(view.locator('[part="notice"]')).toContainText(why);
  });

  test("the dropdown follows the sidecar's tables: a decoder change that would leave one without its analysis doesn't go into the sidecar, and a sidecar handed in without the table shown drops it and the link's name for it", async ({ page }) => {
    const sidecar = readFileSync("fixtures/identify-swd.annotations.toml", "utf8")
      .replace('format = "tickwave-annotations/1"', 'format = "tickwave-annotations/1.3"')
      .replace(
        'include = ["identify-swd.swd.jsonl"]\n',
        'include = ["identify-swd.swd.jsonl"]\n\n[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
          '[[persistence]]\nid = "rises"\nanchor = "SWCLK:rise"\naround = "-1us..3us"\ntraces = [{ channel = "SWDIO" }]\n\n' +
          '[[persistence]]\nid = "transfers"\nanchor = "wire/transfer"\naround = "-1us..12us"\ntraces = [{ channel = "SWDIO" }]\n',
      );
    expect(sidecar).toContain('id = "transfers"');
    await page.route("**/fixtures/tables.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
    await page.addInitScript(() => {
      const w = window as unknown as { told: string[][] };
      w.told = [];
      document.addEventListener("tickwave-persistences", (e) => w.told.push((e as CustomEvent).detail.persistences.map((t: { id: string }) => t.id)));
    });
    const told = () => page.evaluate(() => (window as unknown as { told: string[][] }).told);
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/tables.annotations.toml`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    const table = view.getByLabel("Which persistence view", { exact: true });
    const fold = entry(view, "persistence");
    const options = () => table.locator("option").evaluateAll((os) => os.map((o) => (o as HTMLOptionElement).value));
    await fold.click();
    await expect.poll(options).toEqual(["rises", "transfers"]);
    expect(await told()).toEqual([["rises", "transfers"]]);
    await fold.click();
    // SWD taken off: the sidecar would no longer check, so it keeps the decoder.
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    await view.getByRole("button", { name: "SWD", exact: true }).click();
    await view.getByRole("dialog").getByRole("button", { name: "Take it off", exact: true }).click();
    await expect(page.locator("#problem")).toHaveText(`The decoders' change can't go into the sidecar: persistence 2 ("transfers"): anchor "wire/transfer": no analysis "wire"`);
    expect(await view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText)).toContain('id = "wire"');
    expect(await told()).toEqual([["rises", "transfers"]]);

    // A sidecar handed to the view without the table shown: the dropdown follows, the view shows the
    // timeline, and the link names none.
    await fold.click();
    await expect.poll(options).toEqual(["rises", "transfers"]);
    await table.selectOption("rises");
    const link = async () => new URL(await linkOf(page)).searchParams.get("persistence");
    expect(await link()).toBe("rises");
    const text = (await view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText))!;
    const without = text.replace(/\[\[persistence\]\]\nid = "rises"\n[\s\S]*?(?=\[\[persistence\]\])/, "");
    expect(without).not.toContain('id = "rises"');
    await view.evaluate((v, t) => ((v as unknown as { annotationsText: string }).annotationsText = t), without);
    await expect(view).not.toHaveAttribute("persistence");
    await expect(table).toBeHidden();
    await expect.poll(link).toBeNull();
  });

  test("served by tickwave open (?local), shows the recording without the start or a link to share, from the first paint", async ({ page }) => {
    // The start's display when the parser first adds it: hidden before anything is drawn.
    await page.addInitScript(() => {
      const w = window as unknown as { startAtParse?: string };
      new MutationObserver((_, observer) => {
        const start = document.getElementById("start");
        if (!start) return;
        w.startAtParse = getComputedStyle(start).display;
        observer.disconnect();
      }).observe(document, { childList: true, subtree: true });
    });
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&local`);
    expect((await facts(page)).Recording).toBe("identify-swd.tickwave");
    await viewReady(page);
    await expect(noted(page.locator("tickwave-view"))).toHaveText(IDENTIFY_NOTES);
    expect(await page.evaluate(() => (window as unknown as { startAtParse?: string }).startAtParse)).toBe("none");
    await about(page);
    await expect(inName(page, /^Open another/)).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.locator("#start")).toBeHidden();
    await sending(page);
    await expect(page.locator("#share")).toBeHidden();
    await expect(page.locator("#link-says")).toHaveText("Files from this computer can't be shared by link.");
    // The address the page rewrites keeps it served that way on a reload.
    expect(new URL(page.url()).searchParams.has("local")).toBe(true);
  });

  test("served by tickwave open, names a recording by its file in what it says, not by the address it is served at", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.annotations.toml&local`);
    await expect(refused(page)).toHaveText(/^identify-swd\.annotations\.toml doesn't end in \.tickwave/);
  });

  test("opens a URL from the field, and puts it in the address", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#src").fill("fixtures/session50-cut.tickwave");
    await page.getByRole("button", { name: "Open" }).click();
    const f = await facts(page);
    expect(f.Channels).toBe("SWCLK (analog, V), SWDIO (analog, V), NRST");
    await viewReady(page);
    expect(new URL(page.url()).searchParams.get("src")).toBe("fixtures/session50-cut.tickwave");
  });

  test("opens a local .tickwave through the file input", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("fixtures/identify-swd.4k.tickwave");
    const f = await facts(page);
    // The same capture in nine blocks: the same content id, a file of 6544 bytes.
    expect(f).toMatchObject({ Recording: "identify-swd.4k.tickwave", Size: "5.7 KiB", "Content id": IDENTIFY_ID });
    await viewReady(page);
    await sending(page);
    await expect(page.locator("#link-says")).toHaveText("Files from this computer can't be shared by link.");
    await expect(page.locator("#copy-link")).toBeHidden();
  });

  test("opens a local .tickwave with its sidecar's files", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles(["fixtures/identify-swd.tickwave", "fixtures/identify-swd.annotations.toml", "dist/site/fixtures/identify-swd.swd.jsonl"]);
    await facts(page);
    await viewReady(page);
    await expect(noted(page.locator("tickwave-view"))).toHaveText(IDENTIFY_NOTES);
    await expect(page.locator("#problem")).toBeHidden();
  });

  test("says what is wrong with a sidecar, and still shows the recording", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    // The sidecar names identify-swd.tickwave; this file is identify-swd.4k.tickwave.
    await page.locator("#files").setInputFiles(["fixtures/identify-swd.4k.tickwave", "fixtures/identify-swd.annotations.toml", "dist/site/fixtures/identify-swd.swd.jsonl"]);
    const problem = page.locator("#problem");
    await expect(problem).toContainText("The sidecar has problems, so the recording shows without what breaks a rule:");
    await expect(problem.locator("li")).toContainText(['names "identify-swd.tickwave", not "identify-swd.4k.tickwave"']);
    await expect(noted(page.locator("tickwave-view"))).toHaveText(IDENTIFY_NOTES);
    await expect(page.locator("#stage")).toBeVisible();
  });

  test("says a recording cut off before its end is one; a file as long that isn't one, isn't", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    // Both longer than the end an open reads first, so the open reads their start too.
    const cut = readFileSync("fixtures/swd50-cut.tickwave").subarray(0, 60_000);
    await page.locator("#files").setInputFiles({ name: "cut.tickwave", mimeType: "application/octet-stream", buffer: Buffer.from(cut) });
    await expect(refused(page)).toHaveText("cut.tickwave is a tickwave recording cut off before its end, or still being written.");
    await expect(page.locator("#stage")).toBeHidden();
    await page.locator("#files").setInputFiles({ name: "notes.tickwave", mimeType: "application/octet-stream", buffer: Buffer.from("not a recording\n".repeat(4000)) });
    await expect(refused(page)).toHaveText(/^notes\.tickwave isn't a tickwave recording/);
  });

  test("says a recording cut off before its end, opened by its address, is one: the open reads its start by a Range request", async ({ page }) => {
    // Served as a server that honours Range serves it: the end first, then its first bytes.
    const cut = readFileSync("fixtures/swd50-cut.tickwave").subarray(0, 60_000);
    const ranges: (string | null)[] = [];
    await page.route("**/fixtures/cut-off.tickwave*", async (route) => {
      const range = route.request().headers()["range"] ?? null;
      ranges.push(range);
      const r = /^bytes=(\d*)-(\d*)$/.exec(range ?? "");
      if (!r) return route.fulfill({ status: 200, body: Buffer.from(cut) });
      const [from, to] = r[1] === "" ? [cut.length - Number(r[2]), cut.length - 1] : [Number(r[1]), Math.min(r[2] === "" ? Infinity : Number(r[2]), cut.length - 1)];
      await route.fulfill({ status: 206, headers: { "content-range": `bytes ${from}-${to}/${cut.length}` }, body: Buffer.from(cut.subarray(from, to + 1)) });
    });
    await page.goto(`${SITE}open.html?src=fixtures/cut-off.tickwave`);
    await expect(refused(page)).toHaveText("fixtures/cut-off.tickwave is a tickwave recording cut off before its end, or still being written.");
    // Twice, the second time past the browser's cache, which can hold part of an older file.
    const open = ["bytes=-32768", "bytes=0-7"];
    expect(ranges).toEqual([...open, ...open]);
  });

  test("says a file that is not a recording isn't one, and one that is neither recording nor capture is nothing to open", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles({ name: "notes.tickwave", mimeType: "application/octet-stream", buffer: Buffer.from("not a recording") });
    await expect(refused(page)).toHaveText(/^notes\.tickwave isn't a tickwave recording/);
    await expect(page.locator("#stage")).toBeHidden();
    await page.locator("#files").setInputFiles("../site/favicon-tickwave.ico");
    await expect(refused(page)).toHaveText(/^There's nothing here to open or convert\./);
    await expect(page.locator(".take-row")).toHaveCount(0);
  });

  test("a recording that doesn't open leaves the one that is open, its notes and its place", async ({ page }) => {
    const bad = { name: "notes.tickwave", mimeType: "application/octet-stream", buffer: Buffer.from("not a recording") };
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
    // The page names a recording by its title.
    const name = page.locator("#shown-name");
    await expect(name).toHaveText("A synthetic energy capture");
    await page.locator("tickwave-view").evaluate((v) => ((v as HTMLElement).dataset.was = "open"));
    // Nothing asks about what isn't saved: nothing would be lost.
    let asked = 0;
    page.on("dialog", (d) => (asked++, void d.accept()));
    await page.locator('tickwave-view [part="plot"]').press("Enter");
    await addNote(page.locator("tickwave-view"), "added");
    await page.locator("#files").setInputFiles(bad);
    await expect(refused(page)).toHaveText(/^notes\.tickwave isn't a tickwave recording/);
    // Back to it by its name, or with Escape.
    await page.getByRole("button", { name: "Back to A synthetic energy capture" }).click();
    await expect(page.locator("#name")).toBeFocused();
    await expect(page.locator('tickwave-view[data-was="open"]')).toBeVisible();
    await expect(name).toHaveText("A synthetic energy capture");
    await notesBeside(page);
    await expect(page.locator("#notes .pick", { hasText: /^added/ })).toBeVisible();
    expect(asked).toBe(0);
  });

  test("several recordings are listed, each with its length and channels, and one that doesn't open says so there and leads back to the list", async ({ page }) => {
    const good = (of: string) => ({ name: of, mimeType: "application/octet-stream", buffer: readFileSync(`fixtures/${of}`) });
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles([good("identify-swd.tickwave"), { ...good("energy.tickwave"), name: "notes.tickwave", buffer: Buffer.from("not a recording") }, good("energy.tickwave")]);
    const row = (of: string) => page.locator("#pick-list button", { hasText: of });
    await expect(row("identify-swd.tickwave").locator(".quiet")).toHaveText("524 ms, 2 channels");
    await expect(row("energy.tickwave").locator(".quiet")).toHaveText("30.0 ms, 6 channels");
    await expect(row("notes.tickwave").locator(".quiet")).toHaveText("It doesn't open");
    await expect(page.locator("#stage")).toBeHidden();
    const name = page.locator("#shown-name");
    await row("identify-swd.tickwave").click();
    await expect(name).toHaveText("identify-swd");
    await expect(page.locator("#start")).toBeHidden();
    // The set stays at hand, with the one that is open marked.
    await another(page);
    await expect(row("identify-swd.tickwave")).toHaveAttribute("aria-current", "true");
    await expect(page.locator('#pick-list [aria-current="true"]')).toHaveCount(1);
    await row("notes.tickwave").click();
    await expect(refused(page)).toHaveText(/^notes\.tickwave isn't a tickwave recording/);
    await page.getByRole("button", { name: "Back to the list" }).click();
    await expect(row("identify-swd.tickwave")).toHaveAttribute("aria-current", "true");
    // Pressing the one that is open goes back to it as it stands.
    await page.locator("tickwave-view").evaluate((v) => ((v as HTMLElement).dataset.was = "open"));
    await row("identify-swd.tickwave").click();
    await expect(page.locator("#start")).toBeHidden();
    await expect(page.locator('tickwave-view[data-was="open"]')).toBeVisible();
    await another(page);
    await row("energy.tickwave").click();
    await expect(name).toHaveText("A synthetic energy capture");
    await expect(page.locator("#start")).toBeHidden();
    // One that isn't of the set leaves it behind.
    await page.locator("#files").setInputFiles("fixtures/identify-swd.4k.tickwave");
    await expect(name).toHaveText("identify-swd.4k");
    await another(page);
    await expect(page.getByRole("heading", { name: "Drop a capture here" })).toBeVisible();
  });

  test("a capture or a zip that doesn't open leaves the recording that is open, and its notes", async ({ page }) => {
    const file = (name: string, buffer: Buffer) => ({ name, mimeType: "application/octet-stream", buffer });
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
    await expect(page.locator("#shown-name")).toHaveText("A synthetic energy capture");
    await page.locator("tickwave-view").evaluate((v) => ((v as HTMLElement).dataset.was = "open"));
    let asked = 0;
    page.on("dialog", (d) => (asked++, void d.accept()));
    await page.locator('tickwave-view [part="plot"]').press("Enter");
    await addNote(page.locator("tickwave-view"), "added");
    await notesBeside(page);
    const vcd = readFileSync("../testdata/import/demo-logic.vcd");
    const cases: [Parameters<ReturnType<typeof page.locator>["setInputFiles"]>[0], RegExp][] = [
      [file("cut.vcd", vcd.subarray(0, 40)), /^cut\.vcd couldn't be read: /],
      [[file("one.vcd", vcd), file("two.vcd", vcd)], /^Choose one capture at a time/],
      [file("notes.zip", Buffer.from("not a zip")), /^notes\.zip couldn't be unzipped: /],
      ["fixtures/zip/nothing.zip", /^nothing\.zip holds nothing to open or convert/],
      [file("bad.zip", zipped("bad.tickwave", Buffer.from("not a recording"))), /^bad\.tickwave isn't a tickwave recording/],
      [file("cut.zip", zipped("cut.vcd", vcd.subarray(0, 40))), /^cut\.vcd couldn't be read: /],
    ];
    for (const [files, says] of cases) {
      await page.locator("#files").setInputFiles(files);
      await expect(refused(page)).toHaveText(says);
      await page.keyboard.press("Escape");
      await expect(page.locator("#start")).toBeHidden();
      await expect(page.locator('tickwave-view[data-was="open"]'), String(says)).toBeVisible();
      await expect(page.locator("#notes .pick", { hasText: /^added/ })).toBeVisible();
      await expect(page.locator(".take-row")).toHaveCount(0);
    }
    expect(asked).toBe(0);
    // One that opens takes its place, once the reader has said that the note may go.
    await page.locator("#files").setInputFiles(file("demo-logic.vcd", vcd));
    await expect(page.locator("#save-as")).toHaveValue("demo-logic");
    await expect(page.locator('tickwave-view[data-was="open"]')).toHaveCount(0);
    await expect(page.locator("#start")).toBeHidden();
    expect(asked).toBe(1);
  });

  test("a capture that takes a while to read says so over the recording that is open, and Cancel lets go of it", async ({ page }) => {
    let go = () => {};
    const held = new Promise<void>((r) => (go = r));
    await page.route("**/tickwave-convert-worker.js", async (route) => {
      await held;
      await route.continue();
    });
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
    await expect(page.locator("#shown-name")).toHaveText("A synthetic energy capture");
    await page.locator("tickwave-view").evaluate((v) => ((v as HTMLElement).dataset.was = "open"));
    await page.locator("#files").setInputFiles("../testdata/import/demo-logic.vcd");
    await expect(page.locator("#pass")).toHaveText("Reading demo-logic.vcd");
    await expect(page.locator('tickwave-view[data-was="open"]')).toBeVisible();
    await page.locator("#cancel").click();
    await expect(page.locator("#running")).toBeHidden();
    go();
    // The next is read after it, so an answer to the first would have come by now.
    await page.locator("#files").setInputFiles({ name: "cut.vcd", mimeType: "text/plain", buffer: Buffer.from("$date") });
    await expect(refused(page)).toHaveText(/^cut\.vcd couldn't be read: /);
    await expect(page.locator("#running")).toBeHidden();
    await expect(page.locator('tickwave-view[data-was="open"]')).toBeVisible();
    await expect(page.locator("#save-as")).toBeHidden();
  });

  test("explains a server that refuses a read from another site", async ({ page }) => {
    // Port 8125 is another origin, and sends no Access-Control-Allow-Origin.
    const src = "http://127.0.0.1:8125/dist/site/fixtures/identify-swd.tickwave";
    await page.goto(`${SITE}open.html?src=${encodeURIComponent(src)}`);
    await expect(refused(page)).toContainText("127.0.0.1:8125 didn't send the recording.");
    await expect(refused(page)).toContainText("(CORS)");
  });

  test("explains an address with nothing there", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=fixtures/nothing.tickwave`);
    await expect(refused(page)).toContainText("There's no file at");
    await expect(refused(page)).toContainText("the server answered 404.");
  });
});

test("the overview: tickwave on its plate, a capture beside it, and a section a doc", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${SITE}index.html`);
  await expect(page.locator(".product-id .plate svg")).toHaveCount(1);
  // Beside it, a capture at one annotation, its clock read from the capture's edges.
  const inset = page.locator(".product-figure tickwave-inset");
  await expect(inset.locator("figcaption")).toHaveText("Reading the debug port's ID register");
  await expect(inset.locator(".measure")).toHaveText("SWCLK 999.93 kHz mean of 45 periods");
  // Each example has a way into the viewer, beside it or in its own line.
  await expect(page.locator(".product-figure p a")).toHaveAttribute("href", "open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  await page.locator("#analog").evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  await expect(page.locator("#analog").getByRole("link", { name: / in tickwave$/ })).toHaveAttribute("href", /\/open\.html\?src=[^&]*session50-cut\.tickwave$/);
  // A section a doc, and the docs' rows, their groups on the docs' index.
  await expect(page.locator("section .head h2 a")).toHaveText(["What you can do with it", "What it opens", "On your own page", "Docs"]);
  await expect(page.locator(".doc-rows dt a")).toHaveText(["Using it", "In your page", "The files", "For program and decoder authors", "Building it yourself"]);
  // The sections' rules run the page's width, as on the project's pages.
  expect(await page.evaluate(() => document.querySelector("section")!.getBoundingClientRect().width)).toBe(await page.evaluate(() => document.documentElement.clientWidth));
});

test("the overview's inset keeps its height while it loads, so nothing below it moves", async ({ page }) => {
  // The elements' script and the recording are held back, then let through one at a time.
  const held = (pattern: string) => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    void page.route(pattern, async (route) => {
      await gate;
      await route.continue();
    });
    return release;
  };
  for (const width of [1280, 700, 360]) {
    await page.unroute("**/*");
    await page.setViewportSize({ width, height: 900 });
    const script = held("**/tickwave.js");
    const data = held("**/fixtures/identify-swd.tickwave");
    // A module script holds DOMContentLoaded back, so the page is ready to measure once parsed, its
    // sheets and fonts in.
    await page.goto(`${SITE}index.html`, { waitUntil: "commit" });
    await page.waitForFunction(() => document.readyState !== "loading" && [...document.querySelectorAll<HTMLLinkElement>("link[rel=stylesheet]")].every((l) => l.sheet));
    // In Firefox, fonts.ready does not settle while the script is held.
    await page.evaluate(() => Promise.all([...document.fonts].map((f) => f.load())));
    const below = () => page.locator("#reading").evaluate((s) => s.getBoundingClientRect().top + scrollY);
    const undefinedYet = await below();
    script();
    await page.waitForFunction(() => customElements.get("tickwave-inset") !== undefined);
    const noData = await below();
    data();
    await page.locator(".product-figure tickwave-inset").evaluate((i) => (i as HTMLElement & { settled(): Promise<void> }).settled());
    await expect(page.locator(".product-figure tickwave-inset .measure")).not.toBeEmpty();
    expect([undefinedYet, noData], `${width} px`).toEqual([await below(), await below()]);
    // And the inset, drawn, fills the room kept for it: nothing cut off, and no gap under it.
    const inset = page.locator(".product-figure tickwave-inset");
    const drawn = await inset.locator("figure").evaluate((f) => f.getBoundingClientRect().height);
    const kept = await inset.evaluate((i) => {
      const s = getComputedStyle(i);
      return i.getBoundingClientRect().height - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom);
    });
    expect(drawn, `${width} px`).toBeCloseTo(kept, 0);
  }
});

/** A way from a view in an article to the Open page: what it cites, in the window it stood in, which
 * is neither the recording's nor the one the item or the note comes in by itself. */
for (const [what, of, annotation, window, named] of [
  ["an item", "src=fixtures/decoding.record.tickwave", "wire/transfer/377095057", { start: 377_090_000, end: 377_400_000 }, "Read DP 0x00: OK, 0x6BA02477"],
  ["a note", "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml", "swd/read/377094557", { start: 376_900_000, end: 377_300_000 }, "DPIDR read 0x6BA02477"],
] as const)
  test(`Open in tickwave brings ${what} to the Open page as the view has it: the same stretch on screen, and its card open`, async ({ page, context }) => {
    type Viewer = HTMLElement & { window: { start: number; end: number }; openPage: string; settled(): Promise<void>; show(id: string): Promise<void>; setWindow(a: number, b: number): void };
    await page.goto(`/e2e/pages/view.html?open&${of}`);
    const view = page.locator("#v");
    await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
    await view.evaluate(async (v, [open, id, { start, end }]) => {
      const view = v as Viewer;
      view.openPage = open;
      await view.settled();
      await view.show(id);
      view.setWindow(start, end);
      await view.settled();
    }, [`${SITE}open.html`, annotation, window] as const);
    // Each stretch the Open page has drawn, from its first.
    await context.addInitScript(() => {
      const w = window as unknown as { drew: string[] };
      w.drew = [];
      const see = () => {
        const v = document.querySelector<Viewer>("#view > tickwave-view");
        const s = v?.shadowRoot!.querySelector('[part~="row-name"]') ? JSON.stringify(v.window) : null;
        if (s !== null && w.drew.at(-1) !== s) w.drew.push(s);
        requestAnimationFrame(see);
      };
      see();
    });
    const coming = context.waitForEvent("page");
    await view.getByRole("link", { name: / in tickwave$/ }).click();
    const opened = await coming;
    const there = opened.locator("#view > tickwave-view");
    await expect(shelf(there).locator(".named").first()).toHaveText(named);
    await there.evaluate((v) => (v as Viewer).settled());
    expect(await there.evaluate((v) => (v as Viewer).window)).toEqual(window);
    expect(await opened.evaluate(() => (globalThis as unknown as { drew: string[] }).drew)).toEqual([JSON.stringify(window)]);
  });

test("the overview's open view keeps its room while it loads, so nothing below it moves, and lets it go once drawn", async ({ page }) => {
  // As the inset's test above: the elements' script and the view's recording held back, then let
  // through one at a time.
  const held = (pattern: string) => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    void page.route(pattern, async (route) => {
      await gate;
      await route.continue();
    });
    return release;
  };
  for (const width of [1280, 390]) {
    await page.unroute("**/*");
    await page.setViewportSize({ width, height: 900 });
    const script = held("**/tickwave.js");
    const data = held("**/fixtures/session50-cut.tickwave");
    await page.goto(`${SITE}index.html`, { waitUntil: "commit" });
    await page.waitForFunction(() => document.readyState !== "loading" && [...document.querySelectorAll<HTMLLinkElement>("link[rel=stylesheet]")].every((l) => l.sheet));
    await page.evaluate(() => Promise.all([...document.fonts].map((f) => f.load())));
    const view = page.locator("#analog");
    const below = () => page.locator("#convert").evaluate((s) => s.getBoundingClientRect().top + scrollY);
    const undefinedYet = await below();
    script();
    await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
    const noData = await below();
    data();
    await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
    await expect(view).toHaveClass(/\blaid\b/);
    expect([undefinedYet, noData], `${width} px`).toEqual([await below(), await below()]);
    // The floor gone, the view is as high as its rows: with fewer it's shorter.
    const tall = await view.evaluate((v) => v.getBoundingClientRect().height);
    await view.evaluate((v) => v.setAttribute("channels", "SWCLK"));
    await expect.poll(() => view.evaluate((v) => v.getBoundingClientRect().height), `${width} px`).toBeLessThan(tall - 20);
  }
});

test("the overview's references, inset and views work", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${SITE}index.html`);
  const inset = page.locator(".product-figure tickwave-inset");
  await expect(inset.locator(".measure")).toHaveText("SWCLK 999.93 kHz mean of 45 periods");
  await expect(inset.locator(".key > span")).toHaveText(["probe drives", "target drives"]);
  const ref = page.locator("tickwave-ref[annotation=line-reset]");
  await ref.hover();
  await expect(ref.locator(".pop tickwave-inset figcaption")).toHaveText("Line reset: SWDIO held high for 51 clocks");
  await expect(ref.locator(".pop tickwave-inset .measure")).toHaveText("SWCLK 54.644 µs first edge to last");
  await page.mouse.move(0, 0);
  const capture = page.locator("#capture");
  await expect(capture.locator(".summary .facts")).toHaveText("524 ms; 2 channels: SWCLK, SWDIO; 4.6 KiB");
  // The page writes the capture's title and facts into it: they are still the recording's.
  expect(await capture.evaluate((v) => (v as HTMLElement & { summary: { matches: boolean } | null }).summary?.matches)).toBe(true);
  // A closed view's focus goes to its Open button.
  await capture.evaluate((v) => v.focus());
  await expect(capture.locator(".toggle")).toBeFocused();
  await page.locator("tickwave-ref[annotation=dpidr-ack]").click();
  await expect(capture).toHaveAttribute("open", "");
  await expect(page.locator("#analog").locator(".summary .title")).toHaveText("session50-cut.tickwave");
});

test("on a phone, an example opens with its view in sight and focused, the start gone and the details closed", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`);
  const view = page.locator("#stage tickwave-view");
  await expect(view.locator(".plot")).toBeFocused();
  const box = await view.boundingBox();
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.y + box!.height).toBeLessThanOrEqual(801);
  await expect(page.locator("#start")).toBeHidden();
  await expect(page.locator("#facts")).toBeHidden();
  await factsSay(page, "Content id", "blake3:63773d56");
  // From its name, the start opens another.
  await another(page);
  await page.locator("#src").fill("fixtures/session50-cut.tickwave");
  await page.locator("#annotations").fill("");
  await page.getByRole("button", { name: "Open", exact: true }).click();
  await expect(page.locator("#stage tickwave-view .plot")).toBeFocused();
  await expect(page.locator("#start")).toBeHidden();
});

test("the overview without scripts says what needs them, offers its recordings, and keeps no room for its figure", async ({ browser, request, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(new URL(`${SITE}index.html`, baseURL).href);
  // Playwright's text search skips <noscript>, so the notices are found by where they are.
  await expect(page.locator("noscript > p")).toHaveText([/^The figure needs JavaScript\./, /^The view needs JavaScript\./, /^The recording needs JavaScript to show\./]);
  await expect(page.getByText("Point at a part to see what it is")).toBeHidden();
  await expect(page.getByText("And here's the whole recording")).toBeHidden();
  expect(await page.locator(".product-figure tickwave-inset").evaluate((i) => i.getBoundingClientRect().height)).toBe(0);
  const downloads = await page.locator("a[download]").evaluateAll((as) => as.map((a) => (a as HTMLAnchorElement).href));
  expect(downloads).toHaveLength(5);
  for (const href of downloads) expect((await request.get(href)).ok(), href).toBe(true);
  await context.close();
});

test("the docs sit in the project's doc frame: every doc in a rail, this one's sections, and a bar on a phone", async ({ page }) => {
  // The frame takes the page's column, as wide as on any other page: the docs' sheet narrows only the text.
  const column = () => page.locator("main").evaluate((m) => m.getBoundingClientRect().width);
  await page.goto(`${SITE}open.html`);
  const wide = await column();
  await page.goto(`${SITE}docs/format.html`);
  expect(await column()).toBe(wide);
  const rail = page.getByRole("navigation", { name: "tickwave's docs" });
  // The docs in their groups, this one's open; every link, a subsection's included: those show while
  // the reader is in their section.
  await expect(rail.locator("summary")).toHaveText(["Using it", "In your page", "The files", "For program and decoder authors", "Building it yourself"]);
  expect(await rail.locator("details").evaluateAll((ds) => ds.map((d) => (d as HTMLDetailsElement).open))).toEqual([false, false, true, false, false]);
  await expect(rail.locator('a:not([href^="#"])')).toHaveText(["Getting started", "Viewer", "Decoders", "Native viewer", "Converter", "Render", "Python", "Worked example", "Elements", "Charts", "How it works", "Format", "Decode record", "Sidecar", "Writing a decoder", "JSON answers", "egui crate", "Architecture", "Building"]);
  const sections = await page.locator(".doc :is(h2, h3)[id]").evaluateAll((hs) => hs.map((h) => `#${h.id}`));
  expect(sections).toContain("#blocks");
  expect(await rail.locator('a[href^="#"]').evaluateAll((as) => as.map((a) => a.getAttribute("href")))).toEqual(sections);
  await expect(rail.getByRole("link", { name: "Format" })).toHaveAttribute("aria-current", "page");
  // The section the reader is in is marked as they go.
  // At the top of the window, past the reading line the rail marks by.
  await page.evaluate(() => document.getElementById("blocks")!.scrollIntoView({ block: "start" }));
  await expect(rail.locator('[aria-current="location"]')).toHaveText("Blocks");
  await page.setViewportSize({ width: 360, height: 800 });
  const bar = page.locator(".doc-bar");
  await expect(bar).toBeVisible();
  // The text reflows at the new width; the section goes back to the top.
  await page.evaluate(() => document.getElementById("blocks")!.scrollIntoView({ block: "start" }));
  await expect(bar.locator(".where")).toHaveText("Blocks");
  await bar.click();
  await expect(bar).toHaveAttribute("aria-expanded", "true");
  await expect(rail.getByRole("link", { name: "Sidecar" })).toBeVisible();
});

test("the docs' index lists each doc under its group, and leads to it", async ({ page }) => {
  await page.goto(`${SITE}docs/index.html`);
  // Five groups, each under its heading.
  await expect(page.locator(".doc-groups > div h2.group")).toHaveText(["Using it", "In your page", "The files", "For program and decoder authors", "Building it yourself"]);
  const items = page.locator(".doc-groups li");
  await expect(items.locator("a")).toHaveText(["Getting started", "Viewer", "Decoders", "Native viewer", "Converter", "Render", "Python", "Worked example", "Elements", "Charts", "How it works", "Format", "Decode record", "Sidecar", "Writing a decoder", "JSON answers", "egui crate", "Architecture", "Building"]);
  await expect(items.first().locator("p")).toHaveText("Opening a capture of your own, reading its bus, leaving a note on it, and sending it to somebody or putting it in a page. Then the same from the command line.");
  await items.getByRole("link", { name: "Format" }).click();
  await expect(page).toHaveURL(/docs\/format\.html$/);
});

test("each page names itself to a link preview and to search, by its title, its own name first, its description, its published address and the card", async ({ request, baseURL }) => {
  for (const [path, url, name] of [
    ["index.html", "https://escapement-project.github.io/tickwave/", "tickwave – Escapement Project"],
    ["open.html", "https://escapement-project.github.io/tickwave/open.html", "Open sigrok, VCD, CSV and Saleae captures in your browser – tickwave"],
    ["docs/index.html", "https://escapement-project.github.io/tickwave/docs/", "Docs – tickwave – Escapement Project"],
    ["docs/format.html", "https://escapement-project.github.io/tickwave/docs/format.html", "Format – tickwave – Escapement Project"],
  ]) {
    const html = await (await request.get(new URL(`${SITE}${path}`, baseURL).href)).text();
    const meta = (attr: string, key: string) => new RegExp(`<meta ${attr}="${key}" content="([^"]*)">`).exec(html)?.[1];
    const title = /<title>([^<]*)<\/title>/.exec(html)?.[1];
    expect([...html.matchAll(/<link rel="canonical" href="([^"]*)">/g)].map((m) => m[1]), path).toEqual([url]);
    expect(title, path).toBe(name);
    expect(meta("property", "og:title"), path).toBe(title);
    expect(meta("property", "og:description"), path).toBe(meta("name", "description"));
    expect(meta("property", "og:description")?.length, path).toBeGreaterThan(20);
    expect(meta("property", "og:url"), path).toBe(url);
    expect(meta("property", "og:site_name"), path).toBe("Escapement Project");
    expect(meta("property", "og:image"), path).toBe("https://escapement-project.github.io/tickwave/card-tickwave.png");
    expect([meta("property", "og:image:width"), meta("property", "og:image:height")], path).toEqual(["1200", "630"]);
    expect(meta("property", "og:image:alt"), path).toMatch(/^Escapement Project\. tickwave\. /);
    expect(meta("name", "twitter:card"), path).toBe("summary_large_image");
  }
  // The card is published beside the pages, as a PNG of the size the tags give.
  const card = await request.get(new URL(`${SITE}card-tickwave.png`, baseURL).href);
  expect(card.ok()).toBe(true);
  const png = await card.body();
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([1200, 630]);
});

test("the sitemap lists every page once, by the address its canonical link gives", async ({ request, baseURL }) => {
  const PUBLISHED = "https://escapement-project.github.io/tickwave/";
  const xml = await (await request.get(new URL(`${SITE}sitemap.xml`, baseURL).href)).text();
  expect(xml).toMatch(/^<\?xml version="1.0" encoding="UTF-8"\?>\n<urlset xmlns="http:\/\/www.sitemaps.org\/schemas\/sitemap\/0.9">\n/);
  const locs = [...xml.matchAll(/<loc>([^<]*)<\/loc>/g)].map((m) => m[1]);
  expect(new Set(locs).size).toBe(locs.length);
  // The overview, the Open page, the docs' index and each doc the search knows.
  const { docs } = (await (await request.get(new URL(`${SITE}docs/search.json`, baseURL).href)).json()) as { docs: [string, string][] };
  expect([...locs].sort()).toEqual([PUBLISHED, `${PUBLISHED}open.html`, `${PUBLISHED}docs/`, ...docs.map(([, href]) => `${PUBLISHED}docs/${href}`)].sort());
  for (const loc of locs) {
    const path = loc.slice(PUBLISHED.length).replace(/(^|\/)$/, "$1index.html");
    const html = await (await request.get(new URL(`${SITE}${path}`, baseURL).href)).text();
    expect(/<link rel="canonical" href="([^"]*)">/.exec(html)?.[1], path).toBe(loc);
  }
});

test("a doc's headings link to themselves from h2 down, and its source line names the file it comes from", async ({ page, request }) => {
  await page.goto(`${SITE}docs/format.html`);
  await expect(page.locator(".doc h1 .anchor")).toHaveCount(0);
  const times = page.locator(".doc h2#times .anchor");
  await expect(times).toHaveAttribute("href", "#times");
  await expect(times).toHaveAttribute("aria-label", "Link to this section");
  await expect(times).not.toHaveAttribute("aria-hidden", /./);
  // Every doc's source line links a file that is in the repository, at the published address.
  const REPO = "https://github.com/Escapement-Project/tickwave/blob/HEAD/";
  for (const path of ["getting-started", "viewer", "decoders", "native-viewer", "converter", "python", "worked-example", "elements", "charts", "format", "annotations", "decoding", "egui", "architecture", "building"]) {
    const html = await (await request.get(`${SITE}docs/${path}.html`)).text();
    const href = /<p class="doc-source">From <a href="([^"]+)">tickwave<\/a>, where changes to this page go\.<\/p><\/article>/.exec(html)?.[1];
    expect(href, path).toMatch(new RegExp(`^${REPO.replace(/[./]/g, "\\$&")}`));
    const [file, section] = href!.slice(REPO.length).split("#");
    const text = readFileSync(`../${file}`, "utf8");
    if (section) expect(text, href).toMatch(new RegExp(`^#+ ${section.replace(/-/g, " ")}$`, "im"));
  }
});

test("the search's index holds each doc's sections, as the project defines one", async ({ request }) => {
  const index = (await (await request.get(`${SITE}docs/search.json`)).json()) as { docs: [string, string][]; sections: [number, string, string, string][] };
  const format = index.sections.filter(([d]) => d === index.docs.findIndex(([name]) => name === "Format"));
  // The text before the first heading, under the doc's name; then each h2 and h3 in page order.
  expect(format.slice(0, 3).map(([, id, heading]) => [id, heading])).toEqual([["", "Format"], ["times", "Times"], ["tracks-and-levels", "Tracks and levels"]]);
  expect(format[0][3]).toMatch(/^A tickwave recording holds digital and analog channels/);
  // Plain text, with no doubled spaces.
  for (const [, , , text] of index.sections) expect(text).not.toMatch(/\s{2}/);
});

test("the docs' search finds a section from a doc and from the index, and opens it marked", async ({ page }) => {
  await page.goto(`${SITE}docs/converter.html`);
  const field = page.getByRole("combobox", { name: "Search tickwave's docs" });
  await field.fill("magic");
  const found = page.locator("#found");
  await expect(found).toBeVisible();
  const preamble = found
    .locator('[role="group"]', { has: page.locator(".doc-name", { hasText: /^Format$/ }) })
    .locator('a[role="option"]', { has: page.locator(".h", { hasText: /^Preamble$/ }) });
  await expect(preamble).toBeVisible();
  await preamble.click();
  await expect(page).toHaveURL(/docs\/format\.html\?q=magic#preamble$/);
  await expect(page.locator(".doc mark.hit").first()).toHaveText(/magic/i);
  // On the index, the results take the list's place.
  await page.goto(`${SITE}docs/index.html`);
  await page.getByRole("combobox", { name: "Search tickwave's docs" }).fill("sidecar");
  await expect(page.locator(".doc-groups")).toBeHidden();
  await expect(page.locator("#found .doc-name").first()).toBeVisible();
});

test("a command in the docs has a Copy button, and a command's output has none", async ({ page }) => {
  await page.goto(`${SITE}docs/converter.html`);
  // copy.js wraps each block it gives a button in a .codeblock.
  const commands = await page.locator(".doc pre:has(> code.language-sh)").count();
  expect(commands).toBeGreaterThan(3);
  expect(await page.locator(".doc pre:has(> code.language-text)").count()).toBeGreaterThan(2);
  await expect(page.locator(".doc .codeblock > pre:has(> code.language-sh)")).toHaveCount(commands);
  await expect(page.locator(".doc .codeblock > pre:has(> code.language-sh)").first().locator("xpath=..").getByRole("button", { name: /copy/i })).toHaveCount(1);
  await expect(page.locator(".doc .codeblock > pre:has(> code.language-text)")).toHaveCount(0);
});

test("the main page's code takes the project's colours as a doc's does", async ({ page }) => {
  await page.goto(`${SITE}index.html`);
  const string = page.locator("pre > code.language-html span", { hasText: '"identify-swd.tickwave"' }).first();
  await expect(string).toHaveAttribute("style", "color:var(--code-string)");
});

test("a doc's code takes the project's colours and follows the face", async ({ page }) => {
  await page.goto(`${SITE}docs/annotations.html`);
  const block = page.locator(".doc pre:has(> code.language-toml)").first();
  const comment = block.locator("span", { hasText: "# optional" });
  const string = block.locator("span", { hasText: '"rec.tickwave"' }).first();
  await expect(string).toHaveAttribute("style", "color:var(--code-string)");
  /** The comment's and the string's colours, and the page's inks as it is. */
  const colours = async () => ({
    string: await string.evaluate((s) => getComputedStyle(s).color),
    ...(await comment.evaluate((c) => {
      const ink = (role: string) => {
        const probe = document.body.appendChild(Object.assign(document.createElement("span"), { style: `color: var(${role})` }));
        const colour = getComputedStyle(probe).color;
        probe.remove();
        return colour;
      };
      return { comment: getComputedStyle(c).color, ink: ink("--ink"), ink2: ink("--ink-2") };
    })),
  });
  const day = await colours();
  expect(day.comment).toBe(day.ink2);
  expect(day.string).not.toBe(day.ink);
  await page.evaluate(() => (document.documentElement.dataset.face = "night"));
  const night = await colours();
  expect(night.comment).toBe(night.ink2);
  expect(night.comment).not.toBe(day.comment);
  expect(night.string).not.toBe(night.ink);
  expect(night.string).not.toBe(day.string);
});

test("when the reader asks for more contrast, every code colour keeps 4.5:1 on the code's background, in either face", async ({ browser, baseURL }) => {
  const luminance = (rgb: string) => {
    const [r, g, b] = rgb.match(/\d+(\.\d+)?/g)!.slice(0, 3).map((v) => {
      const c = Number(v) / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: string, b: string) => {
    const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  };
  // The system's face, then a chosen one against it. A context per case: Firefox restyles late
  // after the media is changed on a page already open.
  const cases = [
    { colorScheme: "light", face: null },
    { colorScheme: "dark", face: null },
    { colorScheme: "dark", face: "day" },
    { colorScheme: "light", face: "night" },
  ] as const;
  for (const { colorScheme, face } of cases) {
    const context = await browser.newContext({ contrast: "more", colorScheme });
    const page = await context.newPage();
    await page.goto(new URL(`${SITE}docs/annotations.html`, baseURL).href);
    if (face) await page.evaluate((f) => (document.documentElement.dataset.face = f), face);
    const got = await page.locator(".doc pre").first().evaluate((pre) => {
      const roles = ["keyword", "type", "function", "number", "builtin", "operator", "escape", "string", "parameter"];
      const colours = roles.map((role) => {
        const probe = pre.appendChild(Object.assign(document.createElement("span"), { style: `color: var(--code-${role})` }));
        const colour = getComputedStyle(probe).color;
        probe.remove();
        return [role, colour] as const;
      });
      return { background: getComputedStyle(pre).backgroundColor, ink: getComputedStyle(pre).color, colours };
    });
    for (const [role, colour] of got.colours) {
      const where = `${role} on ${colorScheme} system, face ${face ?? "unset"}`;
      expect(colour, where).not.toBe(got.ink);
      expect(ratio(colour, got.background), where).toBeGreaterThanOrEqual(4.5);
    }
    await context.close();
  }
});

test("every internal link resolves, fragments included", async ({ request, baseURL }) => {
  const start = new URL(`${SITE}index.html`, baseURL).href;
  const seen = new Set<string>([start]);
  const queue = [start];
  const pages = new Map<string, string>();
  const failures: string[] = [];
  let links = 0;
  while (queue.length > 0) {
    const url = queue.shift()!;
    const res = await request.get(url);
    if (!res.ok()) {
      failures.push(`${url}: HTTP ${res.status()}`);
      continue;
    }
    const html = await res.text();
    pages.set(url.split("#")[0].split("?")[0], html);
    const hrefs = [...html.matchAll(/<a [^>]*href="([^"]+)"/g)].map((m) => m[1].replace(/&amp;/g, "&"));
    for (const href of hrefs) {
      if (/^[a-z]+:/i.test(href)) continue;
      links++;
      const target = new URL(href, url);
      // A viewer link names its recording and sidecar: those must exist too.
      for (const key of ["src", "annotations"]) {
        const v = target.searchParams.get(key);
        if (v) {
          const r = await request.get(new URL(v, target).href);
          if (!r.ok()) failures.push(`${url}: ${href}: ${key} ${v}: HTTP ${r.status()}`);
        }
      }
      const pageUrl = target.href.split("#")[0].split("?")[0];
      if (!seen.has(pageUrl)) {
        seen.add(pageUrl);
        if (pageUrl.endsWith(".html")) queue.push(pageUrl);
        else {
          // Anything else a page links to, a file or a document's source, must be there too.
          const r = await request.get(pageUrl);
          if (!r.ok()) failures.push(`${url}: ${href}: HTTP ${r.status()}`);
        }
      }
      if (target.hash) {
        let body = pages.get(pageUrl);
        if (!body) {
          const r = await request.get(pageUrl);
          body = await r.text();
          pages.set(pageUrl, body);
        }
        if (!body.includes(`id="${decodeURIComponent(target.hash.slice(1))}"`)) failures.push(`${url}: ${href}: no ${target.hash}`);
      }
    }
  }
  expect(failures).toEqual([]);
  // All the pages, each reached by a link.
  expect([...pages.keys()].map((u) => u.slice(u.indexOf(SITE) + SITE.length)).sort()).toEqual([
    "docs/annotations.html",
    "docs/answers.html",
    "docs/architecture.html",
    "docs/building.html",
    "docs/charts.html",
    "docs/converter.html",
    "docs/decode-record.html",
    "docs/decoders.html",
    "docs/decoding.html",
    "docs/egui.html",
    "docs/elements.html",
    "docs/format.html",
    "docs/getting-started.html",
    "docs/how-it-works.html",
    "docs/index.html",
    "docs/native-viewer.html",
    "docs/python.html",
    "docs/render.html",
    "docs/viewer.html",
    "docs/worked-example.html",
    "index.html",
    "open.html",
  ]);
  expect(links).toBeGreaterThan(40);
});

test("a diagram GitHub draws links there, and a link to a section published alone goes to its page", async ({ page, request }) => {
  await page.goto(`${SITE}docs/decoding.html`);
  const diagrams = page.locator(".doc p.diagram a");
  await expect(diagrams).toHaveCount((readFileSync("../DECODING.md", "utf8").match(/^```mermaid$/gm) ?? []).length);
  await expect(diagrams.first()).toHaveAttribute("href", "https://github.com/Escapement-Project/tickwave/blob/HEAD/DECODING.md");
  // No diagram's source shows as code.
  expect((await page.locator(".doc pre").allTextContents()).filter((t) => /^\s*(%%|flowchart|sequenceDiagram|gantt)/.test(t))).toEqual([]);
  const index = (await (await request.get(`${SITE}docs/search.json`)).json()) as { sections: [number, string, string, string][] };
  expect(index.sections.filter(([, , , text]) => /flowchart|sequenceDiagram|gantt/.test(text))).toEqual([]);
  // The converter links README.md's "Building and testing", which the site publishes as Building.
  await page.goto(`${SITE}docs/converter.html`);
  await expect(page.locator(".doc a", { hasText: "Building and testing" }).first()).toHaveAttribute("href", "building.html");
  // And one to a heading inside such a section goes to its place on the page.
  await page.goto(`${SITE}docs/getting-started.html`);
  await expect(page.locator(".doc a", { hasText: "When nothing shows" })).toHaveAttribute("href", "elements.html#when-nothing-shows");
});

test("a doc's links to the site's own pages and files are relative, so they work wherever it's served", async ({ page, request }) => {
  await page.goto(`${SITE}docs/getting-started.html`);
  await expect(page.locator(".doc a", { hasText: "a debug probe starting an SWD session" })).toHaveAttribute("href", "../open.html?src=fixtures/identify-swd.tickwave");
  await expect(page.locator(".doc a", { hasText: "the recording" }).first()).toHaveAttribute("href", "../fixtures/identify-swd.tickwave");
  const { docs } = (await (await request.get(`${SITE}docs/search.json`)).json()) as { docs: [string, string][] };
  for (const [, href] of docs) {
    const article = /<article class="doc">([\s\S]*)<\/article>/.exec(await (await request.get(`${SITE}docs/${href}`)).text())![1];
    expect([...article.matchAll(/<a [^>]*href="(https:\/\/escapement-project\.github\.io\/tickwave[^"]*)"/g)].map((m) => m[1]), href).toEqual([]);
  }
});

test("the page Elements opens with works as it's copied, from the release's files and the site's recording", async ({ page }) => {
  await page.goto(`${SITE}docs/elements.html`);
  const shown = await page.locator(".doc pre > code.language-html").first().textContent();
  // The doc names the files of the version built and a recording of the site's, which this build's
  // stand in for here.
  const PUBLISHED = "https://escapement-project.github.io/tickwave/";
  const version = /^version = "(.*)"$/m.exec(readFileSync("../crates/cli/Cargo.toml", "utf8"))![1];
  const release = `${PUBLISHED}v${version}/`;
  expect(shown).toContain(release);
  const body = shown!.replaceAll(release, "/dist/").replaceAll(PUBLISHED, SITE);
  expect(body).not.toContain("https://");
  await page.route(`**${SITE}example.html`, (r) => r.fulfill({ contentType: "text/html", body }));
  await page.goto(`${SITE}example.html`);
  await expect(page.locator("tickwave-view .facts")).toContainText("SWCLK, SWDIO");
  const reference = page.locator("tickwave-ref");
  await reference.hover();
  await expect(reference.locator("tickwave-inset")).toContainText("Reading the debug port's ID register");
  await reference.click();
  await expect(page.locator("tickwave-view")).toHaveAttribute("open", "");
});

const EXPLORERS = ["drawing", "fetching", "stack", "jump"];

/** The page of the interactive figures, each of them started. */
async function explorers(page: Page): Promise<(name: string) => Locator> {
  await page.goto(`${SITE}docs/how-it-works.html`);
  const figure = (name: string) => page.locator(`[data-figure="${name}"]`);
  for (const name of EXPLORERS) {
    await figure(name).scrollIntoViewIfNeeded();
    await expect(figure(name)).toHaveAttribute("data-ready", "");
  }
  return figure;
}

test("How it works: its figures start as the reader comes to them, and take the room they had", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  for (const width of [1100, 360]) {
    await page.setViewportSize({ width, height: 800 });
    const heights = () => page.locator("[data-figure]").evaluateAll((fs) => fs.map((f) => (f as HTMLElement).offsetHeight));
    await page.route("**/how-it-works.js", (r) => r.abort());
    await page.goto(`${SITE}docs/how-it-works.html`);
    await page.evaluate(() => document.fonts.ready);
    const before = await heights();
    await page.unroute("**/how-it-works.js");
    await explorers(page);
    await page.evaluate(() => document.fonts.ready);
    expect(await heights(), `at ${width} px`).toEqual(before);
  }
  expect(errors).toEqual([]);
});

test("How it works: each figure answers the reader, and a plain wheel scrolls the page", async ({ page }) => {
  // Each animation at its end, so the pass has gone by.
  await page.emulateMedia({ reducedMotion: "reduce" });
  const figure = await explorers(page);
  const part = (name: string, p: string) => figure(name).locator(`[data-part="${p}"]`);

  // Drawing: from the whole recording to a window drawn from its edges, one for one, and back.
  await expect(part("drawing", "edges")).toHaveText("200,733,032");
  await part("drawing", "dive").click();
  await expect(part("drawing", "ratio")).toHaveText("1");
  await part("drawing", "whole").click();
  await expect(part("drawing", "window")).toHaveText("29.5 s");
  const trace = part("drawing", "trace");
  await trace.hover();
  const top = await page.evaluate(() => scrollY);
  await page.mouse.wheel(0, 120);
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(top);
  await expect(part("drawing", "window")).toHaveText("29.5 s");
  await trace.hover();
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -300);
  await page.keyboard.up("Control");
  await expect(part("drawing", "window")).not.toHaveText("29.5 s");

  // Fetching: opening it is one request for the file's end, and a zoom asks for more.
  await part("fetching", "open").click();
  await expect(part("fetching", "open-n")).toHaveText("1");
  await expect(part("fetching", "total")).toHaveText("36.2 KB");
  await part("fetching", "view").focus();
  for (let i = 0; i < 6; i++) await page.keyboard.press("+");
  await expect(part("fetching", "total")).not.toHaveText("36.2 KB");
  await expect(part("fetching", "open-n")).toHaveText("0");

  // Decoders: nothing decoded at the start, a memory read further on.
  const scrub = (share: number) => part("stack", "scrub").evaluate((e: HTMLInputElement, share) => {
    e.value = String(Math.round(share * Number(e.max)));
    e.dispatchEvent(new Event("input"));
  }, share);
  await scrub(0);
  await expect(part("stack", "why")).toContainText("Nothing decoded yet");
  await scrub(0.8);
  await expect(part("stack", "why")).toContainText("read 0x00001C08 = 21014798");

  // Checkpoints: a window from the last one before it, never more than one's worth of edges.
  await expect(part("jump", "why")).toContainText("Exact.");
  await part("jump", "jump").focus();
  await page.keyboard.press("End");
  await expect(part("jump", "again-n")).toHaveText("65,565");
  await expect(part("jump", "all-n")).toHaveText("6,791,956");
});

test("How it works: nothing in a figure moves as its values change", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const width of [1100, 760, 360]) {
    await page.setViewportSize({ width, height: 800 });
    const figure = await explorers(page);
    await page.evaluate(() => document.fonts.ready);
    /** Where each part of a figure lies in it, but for the words a line of text holds. */
    const places = (name: string) => figure(name).evaluate((f) => {
      const from = f.getBoundingClientRect();
      const parts = [f, ...f.querySelectorAll(".controls > *, canvas, table, tr, dl > div, dt, dd, .why, figcaption, figcaption p")];
      return parts.map((e) => {
        const r = e.getBoundingClientRect();
        // To a hundredth of a pixel: Firefox gives the same layout a rounding apart.
        return [e.localName, ...[r.left - from.left, r.top - from.top, r.width, r.height].map((v) => v.toFixed(2))].join(" ");
      });
    });
    const still = async (name: string, what: string, act: () => Promise<unknown>) => {
      const before = await places(name);
      await act();
      expect(await places(name), `${name}, ${what}, at ${width} px`).toEqual(before);
    };
    const key = (name: string, canvas: string, k: string) => figure(name).locator(`[data-part="${canvas}"]`).press(k);
    for (let i = 0; i < 9; i++) for (const name of ["drawing", "fetching"]) await still(name, `zoom ${i}`, () => figure(name).getByRole("button", { name: "Zoom in" }).click());
    for (const [name, canvas] of [["drawing", "trace"], ["fetching", "view"]]) for (const k of ["ArrowRight", "ArrowLeft", "-"]) await still(name, k, () => key(name, canvas, k));
    await still("fetching", "opened again", () => figure("fetching").getByRole("button", { name: "Open it again" }).click());
    for (let share = 0; share <= 20; share++) {
      await still("stack", `${share} of 20 along`, () => figure("stack").locator('[data-part="scrub"]').evaluate((e: HTMLInputElement, share) => {
        e.value = String((share / 20) * Number(e.max));
        e.dispatchEvent(new Event("input"));
        return new Promise((done) => requestAnimationFrame(done));
      }, share));
    }
    await key("jump", "jump", "Home");
    for (let i = 0; i < 77; i += 5) await still("jump", `stretch ${i}`, () => key("jump", "jump", "PageDown"));
    await still("jump", "with a record", () => figure("jump").getByLabel("The file carries a decode record").check());
  }
});

test("How it works: the wires follow the pointer, pixel for pixel, and don't step from item to item", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const figure = await explorers(page);
  for (const [name, canvas, y] of [["stack", "tracks", 34], ["jump", "jump", 141]] as const) {
    const wires = figure(name).locator(`[data-part="${canvas}"]`);
    await wires.scrollIntoViewIfNeeded();
    /** A row of the clock's wire. */
    const row = () => wires.evaluate((el: HTMLCanvasElement, y) => new Promise<number[]>((done) => requestAnimationFrame(() => requestAnimationFrame(() => {
      const scale = el.width / el.clientWidth;
      const { data } = el.getContext("2d")!.getImageData(0, Math.round(y * scale), el.width, 1);
      done(Array.from({ length: el.width }, (_, x) => data[4 * x]));
    }))), y);
    const box = (await wires.boundingBox())!;
    await page.mouse.move(box.x + 300, box.y + y);
    await page.mouse.down();
    // Past what tells a drag from a tap.
    await page.mouse.move(box.x + 305, box.y + y);
    let before = await row();
    for (let k = 1; k <= 8; k++) {
      await page.mouse.move(box.x + 305 + 3 * k, box.y + y);
      const after = await row();
      const by = Math.round((3 * after.length) / box.width);
      const [from, to] = [Math.round(after.length * 0.1), Math.round(after.length * 0.6)];
      const off = (shift: number) => after.slice(from, to).filter((v, x) => Math.abs(v - before[from + x - shift]) > 40).length;
      expect(off(by), `${name}, move ${k}`).toBeLessThan((to - from) * 0.05);
      expect(off(0), `${name}, move ${k}`).toBeGreaterThan((to - from) * 0.05);
      before = after;
    }
    await page.mouse.up();
  }
});

test("How it works: each wire of the fetching figure has its own colour", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => localStorage.setItem("face", "day"));
  const figure = await explorers(page);
  const view = figure("fetching").locator('[data-part="view"]');
  await expect(figure("fetching").locator('[data-part="total"]')).toHaveText("36.2 KB");
  // The swatch beside each row's name.
  const seen = () => view.evaluate((canvas: HTMLCanvasElement) => {
    const scale = canvas.width / canvas.clientWidth;
    const pen = canvas.getContext("2d")!;
    const hex = (d: ArrayLike<number>) => `#${[d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
    return [0, 1, 2].map((k) => hex(pen.getImageData(Math.round(6 * scale), Math.round((20 + k * 58 + 10) * scale), 1, 1).data));
  });
  await expect.poll(seen).toEqual(["#0f8a6c", "#2a78d6", "#47525c"]);
});

test("How it works: the fetching figure goes down to single edges at a flag, and says why it stops elsewhere", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const figure = await explorers(page);
  const view = figure("fetching").locator('[data-part="view"]');
  const note = figure("fetching").locator('[data-part="note"]');
  /** How often the clock's row crosses its middle: its edges, once they stand apart. */
  const edges = () => view.evaluate((canvas: HTMLCanvasElement) => {
    const scale = canvas.width / canvas.clientWidth;
    const { data } = canvas.getContext("2d")!.getImageData(0, Math.round((20 + 20 + 16) * scale), canvas.width, 1);
    let [n, was] = [0, false];
    for (let x = 0; x < canvas.width; x++) {
      const at = 4 * x;
      const line = Math.abs(data[at] - data[0]) + Math.abs(data[at + 1] - data[1]) + Math.abs(data[at + 2] - data[2]) > 120;
      if (line && !was) n++;
      was = line;
    }
    return n;
  });
  const dive = figure("fetching").getByRole("button", { name: "Zoom in" });
  for (let i = 0; i < 4; i++) await dive.click();
  await expect.poll(edges).toBeGreaterThan(20);
  for (let i = 0; i < 2; i++) await dive.click();
  await expect.poll(edges).toBeLessThan(5);
  await expect(note).toBeHidden();

  await figure("fetching").getByRole("button", { name: "Whole recording" }).click();
  const box = (await view.boundingBox())!;
  await page.mouse.move(box.x + 0.3 * box.width, box.y + 60);
  await page.keyboard.down("Control");
  for (let i = 0; i < 25; i++) await page.mouse.wheel(0, -500);
  await page.keyboard.up("Control");
  await expect(note).toBeVisible();
});

test("How it works: a window ahead of the pass is provisional, and a decode record makes it exact", async ({ page }) => {
  const figure = await explorers(page);
  const why = figure("jump").locator('[data-part="why"]');
  await figure("jump").getByRole("button", { name: "Run the pass again" }).click();
  await expect(why).toContainText("Provisional.");
  await figure("jump").getByLabel("The file carries a decode record").check();
  await expect(why).toContainText("Exact.");
});

test("How it works: a still stands in for each figure without scripts, or where its data doesn't come", async ({ browser, page, baseURL }) => {
  const stills = 'article img.face-day[src^="img/how-it-works/"]';
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL });
  const plain = await context.newPage();
  await plain.goto(`${SITE}docs/how-it-works.html`);
  await expect(plain.locator(stills)).toHaveCount(4);
  await expect(plain.locator(".explorer").first()).toBeHidden();
  await context.close();
  await page.route("**/how-it-works/*.gz", (r) => r.fulfill({ status: 404 }));
  // The first is near enough the top to start at once.
  await page.goto(`${SITE}docs/how-it-works.html`);
  await expect(page.locator(stills).first()).toBeVisible();
});

test("a page printed with night chosen has dark ink, and the docs' pictures by day", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("face", "night"));
  await page.goto(`${SITE}docs/native-viewer.html`);
  const [day, night] = [page.locator("figure.shot .face-day").first(), page.locator("figure.shot .face-night").first()];
  const ink = () => page.locator("article p").first().evaluate((p) => getComputedStyle(p).color);
  await expect(night).toBeVisible();
  await expect(day).toBeHidden();
  const pale = await ink();
  await page.emulateMedia({ media: "print" });
  await expect(day).toBeVisible();
  await expect(night).toBeHidden();
  expect([pale, await ink()]).toEqual(["rgb(230, 235, 238)", "rgb(17, 23, 29)"]);
});

test("the docs carry FORMAT.md's, DECODE-RECORD.md's and ANNOTATIONS.md's headings", async ({ page }) => {
  for (const [file, path] of [
    ["../FORMAT.md", "docs/format.html"],
    ["../DECODE-RECORD.md", "docs/decode-record.html"],
    ["../ANNOTATIONS.md", "docs/annotations.html"],
  ]) {
    const headings = [...readFileSync(file, "utf8").matchAll(/^(#{1,4}) (.*)$/gm)].map((m) => [m[1].length, m[2].replace(/`/g, "")] as const);
    expect(headings.length).toBeGreaterThan(6);
    await page.goto(`${SITE}${path}`);
    const shown = await page.locator("main :is(h1, h2, h3, h4)").evaluateAll((hs) => hs.map((h) => [Number(h.tagName[1]), h.textContent!.replace(/\s*#$/, "")] as const));
    expect(shown, path).toEqual(headings);
  }
});

const PAGES = [
  ["overview", "index.html"],
  ["viewer", "open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml"],
  ["docs", "docs/index.html"],
  ["getting-started", "docs/getting-started.html"],
  ["elements", "docs/elements.html"],
  ["how-it-works", "docs/how-it-works.html"],
  ["format", "docs/format.html"],
  ["decode-record", "docs/decode-record.html"],
  ["sidecar", "docs/annotations.html"],
  ["converter", "docs/converter.html"],
  ["render", "docs/render.html"],
  ["python", "docs/python.html"],
  ["worked-example", "docs/worked-example.html"],
  ["native-viewer", "docs/native-viewer.html"],
  ["decoders", "docs/decoders.html"],
  ["decoding", "docs/decoding.html"],
  ["answers", "docs/answers.html"],
  ["egui", "docs/egui.html"],
  ["architecture", "docs/architecture.html"],
  ["building", "docs/building.html"],
] as const;

for (const width of [1100, 360]) {
  for (const [name, path] of PAGES) {
    test(`${name} at ${width} px has no sideways scroll`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      await page.emulateMedia({ reducedMotion: "reduce" });
      await page.addInitScript(() => localStorage.setItem("face", "day"));
      await page.goto(`${SITE}${path}`);
      await page.evaluate(() => document.fonts.ready);
      if (name === "viewer") await viewReady(page);
      if (name === "overview") await page.locator("tickwave-inset").evaluate((i) => (i as HTMLElement & { settled(): Promise<void> }).settled());
      await page.waitForTimeout(150);
      const [scroll, client] = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
      expect(scroll, `${name} scrolls sideways at ${width} px`).toBeLessThanOrEqual(client);
    });
  }
}

const SWD = `${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`;
const boxOf = async (l: Locator) => (await l.boundingBox())!;

test.describe("the Open page as a viewer", () => {
  test.use({ viewport: { width: 1440, height: 900 } });

  test("an opened recording has the window, its rows grown into the height, and only the empty page has its words", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await expect(page.getByRole("heading", { name: "Drop a capture here" })).toBeVisible();
    await expect(page.locator("#name")).toBeHidden();
    await page.goto(SWD);
    const view = page.locator("#view > tickwave-view");
    await expect(page.locator("#name")).toHaveText("identify-swd");
    await expect(page.locator("h1:visible")).toHaveCount(0);
    await expect(page.locator("footer")).toBeHidden();
    const box = await boxOf(view);
    // From the site's header to the window's foot.
    const header = await boxOf(page.locator("header"));
    expect([box.x, box.width, box.y, box.y + box.height]).toEqual([0, 1440, header.y + header.height, 900]);
    expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBe(900);
    const rows = view.locator('[part="row-handle"]');
    await expect(rows.nth(1)).toHaveAttribute("aria-valuenow", "84");
    // One the reader sets stays as they set it, though there is height to spare.
    const at = (await boxOf(rows.nth(0))).y;
    await rows.nth(0).press("ArrowUp");
    await expect.poll(async () => (await boxOf(rows.nth(0))).y).toBe(at - 4);
    await expect(rows.nth(1)).toHaveAttribute("aria-valuenow", "84");
  });

  test("a row's edge follows its handle where the rows share the height, those over it staying", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 720 });
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("../testdata/import/demo-logic.vcd");
    const handles = page.locator('#view > tickwave-view [part="row-handle"]');
    await expect(handles).toHaveCount(8);
    const edges = () => handles.evaluateAll((hs) => hs.map((h) => h.getBoundingClientRect().y));
    const before = await edges();
    const each = before[1] - before[0];
    expect(each).toBeGreaterThan(30);
    expect(each).toBeLessThan(84);
    // They shrink and grow with the window.
    await page.setViewportSize({ width: 1440, height: 640 });
    await expect.poll(async () => Math.abs((await edges())[7] - before[7] + 80)).toBeLessThanOrEqual(1);
    await page.setViewportSize({ width: 1440, height: 720 });
    await expect.poll(async () => Math.abs((await edges())[7] - before[7])).toBeLessThanOrEqual(1);
    await handles.nth(4).press("Shift+ArrowDown");
    await expect.poll(async () => Math.abs((await edges())[4] - before[4] - 16)).toBeLessThanOrEqual(1);
    const after = await edges();
    for (const i of [0, 1, 2, 3]) expect(after[i]).toBeCloseTo(before[i], 1);
    // Those under it share what is left, and the last ends where it did.
    expect(after[5] - after[4]).toBeLessThan(each);
    expect(Math.abs(after[7] - before[7])).toBeLessThanOrEqual(1);
  });

  test("rows that don't fit scroll between the strip and the foot", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 480 });
    await page.goto(SWD);
    const view = page.locator("#view > tickwave-view");
    const rows = view.locator('[part="row-handle"]');
    await expect(rows).toHaveCount(2);
    // The page gives the plot the focus once the recording has opened, which would take a key's.
    await expect(view.locator(".plot")).toBeFocused();
    for (const _ of [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) await rows.nth(0).press("Shift+ArrowDown");
    // Its annotations' lane is in, over the rows.
    const rowsBox = view.locator(".scroll");
    await expect.poll(() => rowsBox.evaluate((v) => v.scrollHeight - v.clientHeight)).toBeGreaterThan(60);
    const [bar, foot] = [view.locator(".corner"), view.locator('[part~="foot"]')];
    const before = [await boxOf(bar), await boxOf(foot)];
    expect(before[1].y + before[1].height).toBeLessThanOrEqual(480);
    expect(await rowsBox.evaluate((v) => (v.scrollTop = 60, v.scrollTop))).toBe(60);
    expect([await boxOf(bar), await boxOf(foot)]).toEqual(before);
    expect(await page.evaluate(() => scrollY)).toBe(0);
  });

  test("under the rows, a click places a cursor and a drag moves the window, as on them", async ({ page }) => {
    await page.goto(`${SWD}&window=376ms+392ms`);
    const view = page.locator("#view > tickwave-view");
    await viewReady(page);
    const [plot, drawn] = [await boxOf(view.locator(".plot")), await boxOf(view.locator(".plot canvas"))];
    const y = drawn.y + drawn.height + 40;
    expect(y).toBeLessThan(plot.y + plot.height);
    const state = () => view.evaluate((v) => { const { window: w, cursors: c, selection } = v as unknown as { window: { start: number }; cursors: { a: number | null }; selection: unknown }; return { start: w.start, a: c.a, selection }; });
    const before = await state();
    await page.mouse.click(800, y);
    await expect.poll(async () => (await state()).a).not.toBeNull();
    // Off the cursor, which a press on it takes hold of.
    await page.mouse.move(1000, y);
    await page.mouse.down();
    await page.mouse.move(900, y, { steps: 4 });
    await page.mouse.up();
    await expect.poll(async () => (await state()).start).toBeGreaterThan(before.start);
    expect((await state()).selection).toBeNull();
  });

  test("the shelf and the foot end with the window, and shrink with it", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=${encodeURIComponent("/fixtures/decoding.record.tickwave")}&window=378ms%20382ms`);
    await viewReady(page);
    const view = page.locator("#view > tickwave-view");
    await openList(view, "wire");
    const end = async (part: Locator) => { const b = await boxOf(part); return b.y + b.height; };
    const ends = async () => [await end(shelf(view)), await end(view.locator('[part~="foot"]'))];
    const high = (await boxOf(shelf(view))).height;
    expect(high).toBeGreaterThan(300);
    const [over, foot] = await ends();
    expect(foot).toBeLessThanOrEqual(900);
    expect(foot).toBeGreaterThan(880);
    expect(over).toBeLessThan(foot);
    await page.setViewportSize({ width: 1440, height: 560 });
    await expect.poll(async () => Math.abs((await ends())[1] - foot + 340)).toBeLessThanOrEqual(1);
    await expect.poll(async () => (await boxOf(shelf(view))).height).toBeLessThan(high);
    // Rows taller than the window scroll over it, and it keeps its place.
    await unfold(view, "SWD");
    await view.locator('[part="row-handle"]').first().press("End");
    await expect.poll(() => view.locator(".scroll").evaluate((v) => v.scrollHeight > v.clientHeight)).toBe(true);
    await page.waitForTimeout(300);
    expect(Math.abs((await ends())[1] - foot + 340)).toBeLessThanOrEqual(1);
  });

  test("a capture's channels stand at their rows and take nothing from the plot, which the file's notes stand beside", async ({ page }) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles("../testdata/import/demo-logic.vcd");
    const [view, editor] = [page.locator("tickwave-view"), page.locator("#editor")];
    const rows = page.locator(".take-row");
    await expect(rows).toHaveCount(8);
    expect((await boxOf(page.locator("#view"))).width).toBe(1440);
    // Each over its own channel's grip, which the view draws.
    for (const name of ["libsigrok.D0", "libsigrok.D7"]) {
      const [row, grip] = [await boxOf(page.locator(`.take-row[data-source="${name}"]`)), await boxOf(view.locator(`.grip[aria-label^="Move ${name},"]`))];
      expect(Math.abs(row.y + row.height / 2 - grip.y - grip.height / 2)).toBeLessThanOrEqual(2);
    }
    await addNote(view, "One");
    await notesBeside(page);
    const [plot, list] = [await boxOf(page.locator("#view")), await boxOf(editor)];
    expect(list.x).toBeGreaterThanOrEqual(plot.x + plot.width);
    await expect(rows).toHaveCount(8);
    await editor.getByRole("button", { name: "Shut" }).click();
    await expect(editor).toBeHidden();
    expect((await boxOf(page.locator("#view"))).width).toBe(1440);
  });

  test("on the narrowest phone a decoder's choice of kind reads whole", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 640 });
    const recipe = (decoder: string, inputs: string) => `[[decode]]\nid = "one"\ndecoder = "${decoder}"\nversion = 1\ninputs = { ${inputs} }\n`;
    for (const [file, of] of [["i2c", recipe("i2c", 'SCL = "SCL", SDA = "SDA"')], ["spi", recipe("spi", 'SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1"')]]) {
      await page.goto(`${SITE}open.html`);
      await page.locator("#files").setInputFiles(`fixtures/${file}.tickwave`);
      const view = page.locator("tickwave-view");
      await viewReady(page);
      await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), of);
      await view.locator('.foot [data-key="decoder one"]').click();
      const kinds = view.locator(".list select.kinds");
      await expect(kinds).toBeVisible();
      const [is, whole] = await kinds.evaluate((k: HTMLElement) => {
        const is = k.offsetWidth;
        k.style.flex = "none";
        return [is, k.offsetWidth];
      });
      expect(is, file).toBe(whole);
      expect(await page.evaluate(() => document.documentElement.scrollWidth), file).toBe(320);
    }
  });

  test("what the corner drops down stays on the screen, on a phone over its foot", async ({ page }) => {
    for (const width of [1280, 700, 390, 320]) {
      await page.setViewportSize({ width, height: 844 });
      for (const local of ["", "&local"]) {
        await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave${local}`);
        await viewReady(page);
        for (const open of [about, sending]) {
          await open(page);
          const sheet = page.locator(".pop:visible");
          await expect(sheet).toHaveCount(1);
          const where = `${width} px${local}, ${await sheet.getAttribute("id")}`;
          await expect.poll(async () => (await boxOf(sheet)).y + (await boxOf(sheet)).height, where).toBeLessThanOrEqual(844);
          const box = await boxOf(sheet);
          expect(box.x, where).toBeGreaterThanOrEqual(0);
          expect(box.x + box.width, where).toBeLessThanOrEqual(width);
          if (width <= 640) expect([box.x, box.width, box.y + box.height], where).toEqual([0, width, 844]);
          await page.keyboard.press("Escape");
          await expect(sheet).toHaveCount(0);
        }
      }
    }
  });

  for (const pressed of [false, true]) test(`what the name dropped down before the notes were read has them once they are${pressed ? ", and not under a press" : ""}`, async ({ page }) => {
    let read = () => {};
    const held = new Promise<void>((r) => (read = r));
    await page.route("**/identify-swd.swd.jsonl", async (route) => {
      await held;
      await route.continue();
    });
    await page.goto(SWD);
    const notes = page.locator("#brief dt", { hasText: "Notes" }).locator("+ dd");
    const open = page.locator("#entries button").first();
    await page.locator("#name").click();
    await expect(notes).toHaveText("none");
    await expect(page.locator("#edit")).toHaveCount(0);
    await open.focus();
    if (pressed) {
      await open.hover();
      await page.mouse.down();
    }
    read();
    await expect(noted(page.locator("tickwave-view"))).toHaveText(IDENTIFY_NOTES);
    if (pressed) {
      await expect(notes).toHaveText("none");
      // Let go off the entry, the press comes to nothing.
      await page.locator("#about-name").hover();
      await page.mouse.up();
    }
    await expect(notes).toHaveText(IDENTIFY_NOTES);
    await expect(page.locator("#edit")).toBeVisible();
    await expect(open).toBeFocused();
  });

  test("what Send dropped down before all the notes were read counts them once they are", async ({ page }) => {
    await page.addInitScript(() => {
      const said: (string | null)[] = ((window as unknown as { said: (string | null)[] }).said = []);
      // Pressed as soon as it shows, while the rest of the notes are being read.
      new MutationObserver(() => {
        const send = document.querySelector<HTMLElement>("#send");
        if (!send?.checkVisibility() || said.length > 0) return;
        send.click();
        said.push(document.querySelector("#file-says")!.textContent);
      }).observe(document, { subtree: true, childList: true, attributes: true });
    });
    // Until a press came in time.
    await expect(async () => {
      await page.goto(`${SITE}open.html`);
      await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
      await expect.poll(() => page.evaluate(() => (window as unknown as { said: string[] }).said)).toEqual(["Its 0+ notes go along"]);
    }).toPass();
    await expect(page.locator("#file-says")).toHaveText("Its 5 notes go along");
  });

  test("on a phone the notes' list comes under the view, which gives it the room", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(SWD);
    await notesBeside(page);
    const [plot, editor] = [await boxOf(page.locator("#view")), await boxOf(page.locator("#editor"))];
    expect(editor.y).toBeGreaterThanOrEqual(plot.y + plot.height);
    expect(editor.y + editor.height).toBeGreaterThan(700);
    expect(await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.scrollHeight])).toEqual([390, 844]);
  });

  for (const [button, sheet] of [["name", "about"], ["send", "sending"]] as const)
    test(`what the corner's #${button} drops down before the view has drawn stays open, with the focus, once it has`, async ({ page }) => {
      // Pressed just before the page hears that the view has drawn.
      await page.addInitScript((id) => window.addEventListener("tickwave-ready", () => document.getElementById(id)!.click(), { capture: true, once: true }), button);
      await page.goto(SWD);
      await viewReady(page);
      await expect(page.locator(`#${sheet}`)).toBeVisible();
      await expect(page.locator(`#${sheet}`)).toBeFocused();
    });

  test("what the corner drops down goes at its ×, a press elsewhere, the button again and Escape, which gives the button the focus and leaves the view its selection", async ({ page }) => {
    await page.goto(SWD);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    await openList(view, "notes");
    for (const [open, button] of [[about, "#name"], [sending, "#send"]] as const) {
      const [b, sheet] = [page.locator(button), page.locator(".pop:visible")];
      await open(page);
      await expect(b).toHaveAttribute("aria-expanded", "true");
      await sheet.getByRole("button", { name: "Shut" }).click();
      await expect(sheet).toHaveCount(0);
      await expect(b).toBeFocused();
      await expect(b).toHaveAttribute("aria-expanded", "false");
      await open(page);
      await b.click();
      await expect(sheet).toHaveCount(0);
      await open(page);
      await page.keyboard.press("Escape");
      await expect(sheet).toHaveCount(0);
      await expect(b).toBeFocused();
      // The Escape was the sheet's: the view's list is still open.
      await expect(rows(view).first()).toBeVisible();
      await open(page);
      await page.locator("header").click({ position: { x: 2, y: 2 } });
      await expect(sheet).toHaveCount(0);
    }
  });

  test("Send gives the file as it came where nothing was added to it, and says what goes along with it and with the link", async ({ page }) => {
    await page.goto(`${SITE}open.html?src=fixtures/session50-cut.tickwave`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    const says = () => page.locator("#sending").evaluate((s) => ["#link-says", "#file-says", "#file-name"].map((of) => s.querySelector(of)!.textContent));
    const sent = async () => {
      const [d] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), sendFile(page)]);
      return { name: d.suggestedFilename(), bytes: readFileSync((await d.path())!) };
    };
    await sending(page);
    expect(await says()).toEqual(["", "No notes in it yet", "session50-cut.tickwave"]);
    const plain = readFileSync("dist/site/fixtures/session50-cut.tickwave");
    const as = await sent();
    expect(as.name).toBe("session50-cut.tickwave");
    expect(as.bytes.equals(plain)).toBe(true);
    // A note: it goes with the file and not with the link, and sending the file saves it.
    await addNote(view, "Mine");
    await expect(page.locator("#save")).toBeVisible();
    await sending(page);
    expect(await says()).toEqual(["Your notes don't go along", "Its note goes along", "session50-cut.tickwave"]);
    const whole = await sent();
    expect(whole.bytes.length).toBeGreaterThan(plain.length);
    const file = test.info().outputPath(whole.name);
    writeFileSync(file, whole.bytes);
    expect(execFileSync(process.execPath, ["scripts/bundled.ts", file, "session50-cut.annotations.toml"], { encoding: "utf8" })).toContain('label = "Mine"');
    await expect(page.locator("#save")).toBeHidden();
    await expect(page.locator("#edit-state")).toHaveText("Saved");
    // The note still isn't at the link's address.
    await sending(page);
    expect((await says())[0]).toBe("Your notes don't go along");
  });

  test("Discard the changes, once the reader says so, puts the notes and the decoders back as they were saved", async ({ page }) => {
    const answer = { yes: false };
    const asked: string[] = [];
    page.on("dialog", (d) => (asked.push(d.message()), void (answer.yes ? d.accept() : d.dismiss())));
    await page.goto(SWD);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    await expect(noted(view)).toHaveText(IDENTIFY_NOTES);
    const file = await view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
    const decoders = () => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id));
    await addNote(view, "Mine");
    await expect(noted(view)).toHaveText(String(+IDENTIFY_NOTES + 1));
    await view.locator('[part~="add-row"]').click();
    const form = view.locator(".decoder-dialog");
    await form.locator("input.find").fill("clock");
    await form.locator("[role=option]").first().click();
    await form.locator("select").first().selectOption({ index: 1 });
    await form.getByRole("button", { name: "Put it on", exact: true }).click();
    await expect.poll(decoders).toEqual(["clock"]);
    await fromPageMenu(page, "stage", "Discard the changes");
    expect(asked).toEqual(["The annotations have changes that aren't saved. Discard the changes and lose them?"]);
    await expect(noted(view)).toHaveText(String(+IDENTIFY_NOTES + 1));
    answer.yes = true;
    await fromPageMenu(page, "stage", "Discard the changes");
    await expect(noted(view)).toHaveText(IDENTIFY_NOTES);
    await expect.poll(decoders).toEqual([]);
    await expect(page.locator("#save")).toBeHidden();
    await expect(page.locator("#name")).toBeFocused();
    expect((await view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText)) ?? file).toBe(file ?? readFileSync("fixtures/identify-swd.annotations.toml", "utf8"));
  });

  test("Discard the changes puts a decoder's settings back as they were last saved", async ({ page }) => {
    page.on("dialog", (d) => void d.accept());
    const toml = 'format = "tickwave-annotations/1.1"\nrecording_id = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c"\n\n[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { baud = 115200 }\n';
    await page.route(/\/uart\.annotations\.toml$/, (route) => (route.request().isNavigationRequest() ? route.continue() : route.fulfill({ contentType: "application/toml", body: toml })));
    await page.goto(`${SITE}open.html?src=../../fixtures/uart.tickwave&annotations=../../fixtures/uart.annotations.toml`);
    await viewReady(page);
    const view = page.locator("tickwave-view");
    const bauds = () => view.evaluate((v) => (v as unknown as { decoders: { settings: { baud?: number } }[] }).decoders.map((d) => d.settings.baud));
    await expect.poll(bauds).toEqual([115_200]);
    const set = async (baud: string) => {
      await view.locator(".track-name > button.name").and(view.getByRole("button", { name: "UART", exact: true })).click();
      const form = view.locator(".decoder-dialog");
      await form.getByRole("textbox", { name: "Baud rate", exact: true }).fill(baud);
      await form.getByRole("button", { name: "Shut", exact: true }).click();
    };
    await set("57600");
    await expect.poll(bauds).toEqual([57_600]);
    await fromPageMenu(page, "stage", "Discard the changes");
    await expect.poll(bauds).toEqual([115_200]);
    await expect(page.locator("#save")).toBeHidden();
    // Saved since, they are what a later discard keeps.
    await set("57600");
    await expect.poll(bauds).toEqual([57_600]);
    await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
    await expect(page.locator("#save")).toBeHidden();
    await addNote(view, "Mine");
    await fromPageMenu(page, "stage", "Discard the changes");
    await expect(noted(view)).toHaveText("0");
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    expect(await bauds()).toEqual([57_600]);
    await expect(page.locator("#save")).toBeHidden();
  });
});
