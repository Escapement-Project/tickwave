// The Open page's start: what it does with nothing open, and over a recording that is, which stays as
// it is until something takes its place.

import { test, expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { another, refused } from "./corner.ts";
import { addNote } from "./note.ts";

const PAGE = "/dist/site/open.html";
const LINKED = `${PAGE}?src=fixtures/session50-cut.tickwave`;
const EXPORT = "../testdata/saleae/identify-swd";

const start = (page: Page) => page.locator("#start");
const name = (page: Page) => page.locator("#shown-name");
const sized = (file: string, buffer: Buffer) => ({ name: file, mimeType: "application/octet-stream", buffer });

/** Drops `files` on what `on` finds, as a browser does: at the element under the pointer. */
async function drop(page: Page, on: string, files: string[]): Promise<void> {
  const data = await page.evaluateHandle((files) => {
    const data = new DataTransfer();
    for (const { name, bytes } of files) data.items.add(new File([Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0))], name));
    return data;
  }, files.map((f) => ({ name: basename(f), bytes: readFileSync(f).toString("base64") })));
  for (const type of ["dragover", "drop"]) await page.dispatchEvent(on, type, { dataTransfer: data });
}

test("over a recording, the start covers it and keeps the keys to itself, at every width", async ({ page }) => {
  await page.goto(LINKED);
  await expect(name(page)).toHaveText("session50-cut");
  for (const [width, height] of [[1440, 900], [700, 844], [390, 844], [320, 568]]) {
    await page.setViewportSize({ width, height });
    await another(page);
    const at = `${width} px`;
    const box = (await start(page).boundingBox())!;
    expect([box.x, box.width, box.y + box.height], at).toEqual([0, width, height]);
    expect(await start(page).evaluate((s) => s.scrollWidth - s.clientWidth), at).toBe(0);
    // Nothing of the recording under it can be pressed or reached.
    expect(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)!.closest("#start") !== null, [width / 2, height - 8]), at).toBe(true);
    await page.locator("#examples a").last().focus();
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.closest("#stage") === null), at).toBe(true);
    await start(page).focus();
    await page.keyboard.press("Escape");
    await expect(start(page)).toBeHidden();
    await expect(page.locator("#name")).toBeFocused();
  }
});

test("an address is tried before the recording that is open is put away, and keeping what isn't saved goes back to it", async ({ page }) => {
  await page.goto(LINKED);
  await page.locator('tickwave-view [part="plot"]').press("Enter");
  await addNote(page.locator("tickwave-view"), "Mine");
  await expect(page.locator("#save")).toBeVisible();
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.message());
    void (asked.length > 1 ? d.accept() : d.dismiss());
  });
  const to = async (src: string) => {
    await page.locator("#src").fill(src);
    await page.locator("#by-url").getByRole("button", { name: "Open", exact: true }).click();
  };
  await another(page);
  await to("fixtures/nothing.tickwave");
  await expect(page.locator("#refused-name")).toHaveText("nothing.tickwave");
  await expect(refused(page)).toContainText("the server answered 404.");
  expect(asked).toEqual([]);
  await to("fixtures/identify-swd.tickwave");
  await expect(start(page)).toBeHidden();
  expect(asked).toEqual(["The annotations have changes that aren't saved. Open another recording and lose them?"]);
  await expect(name(page)).toHaveText("session50-cut");
  await expect(page.locator("#save")).toBeVisible();
  await another(page);
  await to("fixtures/identify-swd.tickwave");
  await expect(name(page)).toHaveText("identify-swd");
  expect(asked).toHaveLength(2);
});

test("a slow address says that it is being read, in the place, and Cancel leaves what is open", async ({ page }) => {
  await page.goto(LINKED);
  await page.route("**/fixtures/identify-swd.tickwave*", () => {});
  await another(page);
  await page.locator("#src").fill("fixtures/identify-swd.tickwave");
  await page.locator("#src").press("Enter");
  await expect(page.locator("#drop #pass")).toHaveText("Reading identify-swd.tickwave");
  await expect(page.locator("#drop h1").first()).toBeHidden();
  await page.locator("#cancel").click();
  await expect(start(page)).toBeFocused();
  await expect(page.getByRole("heading", { name: "Drop a capture here" })).toBeVisible();
  await page.getByRole("button", { name: "Back to session50-cut" }).click();
  await expect(page.locator("tickwave-view")).toBeVisible();
});

test("a first capture's progress stands in the place", async ({ page }) => {
  await page.route("**/tickwave-convert-worker.js", () => {});
  await page.goto(PAGE);
  const place = await page.locator("#drop").boundingBox();
  await page.locator("#files").setInputFiles("../testdata/import/demo-logic.vcd");
  await expect(page.locator("#drop #pass")).toHaveText("Reading demo-logic.vcd");
  expect(await page.locator("#drop").boundingBox()).toEqual(place);
});

test("what is dropped opens: anywhere on the start, and on a recording opened by its address", async ({ page }) => {
  await page.goto(PAGE);
  await drop(page, "#by-url", ["fixtures/energy.tickwave"]);
  await expect(name(page)).toHaveText("A synthetic energy capture");
  await page.goto(LINKED);
  await expect(name(page)).toHaveText("session50-cut");
  await drop(page, "#stage", ["fixtures/energy.tickwave"]);
  await expect(name(page)).toHaveText("A synthetic energy capture");
  // On one from this computer, it joins.
  await drop(page, "#stage", ["fixtures/identify-swd.tickwave"]);
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
});

test("Logic 2's own file: the clicks that export it are drawn, and the folder they write opens from there", async ({ page }) => {
  await page.goto(PAGE);
  await expect(page.locator("#folder-it-wrote")).toBeHidden();
  await page.locator("#files").setInputFiles(sized("session.sal", Buffer.from("PK")));
  await expect(page.locator("#refused-name")).toHaveText("session.sal");
  await expect(page.locator("#steps li")).toHaveText(["Options, at the lower right", "Export Raw Data", "Binary, not CSV"]);
  // It is that refusal's alone: back at the start, there is nothing it wrote.
  await page.locator("#files").setInputFiles(["fixtures/identify-swd.tickwave", "fixtures/energy.tickwave"]);
  await expect(page.locator("#pick-list button")).toHaveCount(2);
  await expect(page.locator("#folder-it-wrote")).toBeHidden();
  await page.locator("#files").setInputFiles(sized("session.sal", Buffer.from("PK")));
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.getByRole("button", { name: "Choose the folder it wrote" }).click()]);
  await chooser.setFiles(EXPORT);
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await expect(page.locator("#save-as")).toHaveValue("identify-swd");
  // Another refusal has no such steps.
  await page.locator("#files").setInputFiles(sized("notes.txt", Buffer.from("words")));
  await expect(page.locator("#refused-name")).toHaveText("notes.txt");
  await expect(page.locator("#steps")).toBeHidden();
  await expect(page.locator("#folder-it-wrote")).toBeHidden();
});

test("the examples are drawn small, each from end to end, and read only as they come near", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => void (r.url().endsWith(".tickwave") && asked.push(basename(r.url()))));
  await page.setViewportSize({ width: 390, height: 300 });
  await page.goto(PAGE);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  expect(asked).toEqual([]);
  const first = page.locator("#examples .try").first();
  await first.scrollIntoViewIfNeeded();
  await expect(first.locator(".quiet")).toHaveText("524 ms, 2 channels");
  await expect(first.locator(".small.drawn")).toHaveCount(1);
  // SWCLK and SWDIO idle, with a session from 376.7 ms of 523.6: ink along both lanes, and more there.
  const inked = await first.locator(".small").evaluate(async (box) => {
    const img = new Image();
    img.src = /url\("(.*)"\)/.exec((box as HTMLElement).style.getPropertyValue("--drawn"))![1];
    await img.decode();
    const c = new OffscreenCanvas(img.width, img.height);
    const ctx = c.getContext("2d")!;
    ctx.drawImage(img, 0, 0);
    const of = (x: number) => {
      const d = ctx.getImageData(Math.round(x * img.width), 0, 1, img.height).data;
      let n = 0;
      for (let i = 3; i < d.length; i += 4) n += d[i] > 40 ? 1 : 0;
      return n;
    };
    const all = Array.from({ length: 200 }, (_, i) => of(i / 200));
    return { wide: img.width / (box as HTMLElement).clientWidth, idle: of(0.2), end: of(0.97), most: Math.max(...all), at: all.indexOf(Math.max(...all)) / 200 };
  });
  expect(inked.wide).toBe(2);
  expect(inked.idle).toBeGreaterThan(0);
  expect(inked.end).toBeGreaterThan(0);
  expect(inked.most).toBeGreaterThan(5 * inked.idle);
  expect(inked.at).toBeGreaterThan(0.71);
  expect(inked.at).toBeLessThan(0.8);
});

test("a GitHub attachment's address given over a recording shows its steps, and going back brings the recording's link back", async ({ page }) => {
  await page.goto(LINKED);
  await expect(name(page)).toHaveText("session50-cut");
  await another(page);
  await page.locator("#src").fill("https://github.com/user-attachments/files/30440851/identify-swd.zip");
  await page.locator("#src").press("Enter");
  await expect(page.locator("#attached")).toBeVisible();
  expect(new URL(page.url()).searchParams.get("src")).toContain("github.com");
  await page.getByRole("button", { name: "Back to session50-cut" }).click();
  await expect(page.locator("tickwave-view")).toBeVisible();
  expect(new URL(page.url()).searchParams.get("src")).toBe("fixtures/session50-cut.tickwave");
});

test("by the keyboard alone: files, an address, an example, and one of a set", async ({ page }) => {
  await page.goto(PAGE);
  await start(page).focus();
  const at = () => page.evaluate(() => { const a = document.activeElement as HTMLElement; return a.id || a.textContent!.trim() || a.tagName; });
  const passed: string[] = [];
  for (let i = 0; i < 7; i++) {
    await page.keyboard.press("Tab");
    passed.push(await at());
  }
  expect(passed.slice(0, 5)).toEqual(["files", "▾", "src", "Open", "Its sidecar's address, if it has one"]);
  await page.locator("#files").setInputFiles(["fixtures/identify-swd.tickwave", "fixtures/energy.tickwave"]);
  await expect(page.locator("#pick-list button")).toHaveCount(2);
  await expect(start(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(name(page)).toHaveText("identify-swd");
  await expect(page.locator("tickwave-view .plot")).toBeFocused();
});
