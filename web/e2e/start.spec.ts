// The Open page's start: what it does with nothing open, and over a recording that is, which stays as
// it is until something takes its place.

import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { another, refused } from "./corner.ts";
import { addNote } from "./note.ts";
import { noted } from "./shelf.ts";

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

test("the start's examples are as high before what they hold is known as after", async ({ page }) => {
  let go = () => {};
  const held = new Promise<void>((r) => (go = r));
  await page.route("**/fixtures/*.tickwave", async (route) => { await held; await route.continue(); });
  await page.goto(PAGE);
  await page.evaluate(() => document.fonts.ready);
  const [examples, said] = [page.locator("#examples"), page.locator("#examples .try .quiet")];
  const high = () => examples.evaluate((e) => e.getBoundingClientRect().height);
  await expect(said).toHaveText(["", ""]);
  const was = await high();
  go();
  await expect(said).toHaveText([/channels/, /channels/]);
  expect(await high()).toBe(was);
});

for (const width of [1280, 1000, 390]) {
  test(`at ${width}, files that are refused, once and again, move nothing on the start`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(PAGE);
    const places = () =>
      page.evaluate(() =>
        ["#drop", "#drop .split", "#by-url", "#examples"].map((s) => {
          const r = document.querySelector(s)!.getBoundingClientRect();
          return [s, r.top + scrollY, r.left];
        }),
      );
    await expect(page.locator("#blank")).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const was = await places();
    for (const names of [["notes.txt"], ["one.txt", "two.pdf"]]) {
      await page.locator("#files").setInputFiles(names.map((n) => sized(n, Buffer.from("words"))));
      await expect(page.locator("#refused-name")).toHaveText(names.length > 1 ? "2 files" : names[0]);
      await expect(page.locator("#blank")).toBeHidden();
      expect(await places()).toEqual(was);
    }
  });
}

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

/** The first `to` bytes of a fixture, as its recorder left them where it stopped there. */
const cutAt = (of: string, to: number) => sized("cut.tickwave", readFileSync(`fixtures/${of}.tickwave`).subarray(0, to));

/** The copy `tickwave repair` makes of `cut`, and its id. */
function repaired(cut: Buffer): { bytes: Buffer; id: string } {
  const dir = mkdtempSync(join(tmpdir(), "tickwave-repair-"));
  try {
    writeFileSync(join(dir, "cut.tickwave"), cut);
    const copy = join(dir, "cut-repaired.tickwave");
    execFileSync(...tickwaveCommand("repair", join(dir, "cut.tickwave"), "-o", copy), { stdio: "ignore" });
    const [program, args] = tickwaveCommand("info", copy);
    return { bytes: readFileSync(copy), id: /blake3:\w+/.exec(execFileSync(program, args, { encoding: "utf8" }))![0] };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a recording cut off is drawn up to where it goes, and Repair a copy downloads the copy the command writes, and opens it", async ({ page }) => {
  await page.goto(PAGE);
  // Cut within its footer, so all it recorded is there.
  const cut = cutAt("identify-swd", 4700);
  const whole = repaired(cut.buffer);
  const notes = `format = "tickwave-annotations/1.1"\nrecording_id = "${whole.id}"\n\n[[annotation]]\nid = "mine"\nstart = "100 ms"\nend = "110 ms"\nchannels = ["SWCLK"]\nlabel = "Mine"\n`;
  await page.locator("#files").setInputFiles([cut, sized("cut.annotations.toml", Buffer.from(notes))]);
  await expect(refused(page)).toHaveText(/^cut\.tickwave is a tickwave recording cut off before its end/);
  await expect(page.locator("#left-to")).toHaveText("What there is goes up to 523.583100 ms.");
  await expect(page.locator("#left .small.drawn")).toBeVisible();
  await expect(page.locator("#stays")).toBeVisible();
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Repair a copy" }).click()]);
  expect(download.suggestedFilename()).toBe("cut-repaired.tickwave");
  expect(readFileSync(await download.path()).equals(whole.bytes), "the copy is the CLI's").toBe(true);
  await expect(name(page)).toHaveText("cut-repaired");
  await expect(start(page)).toBeHidden();
  await expect(page.locator("#found")).toBeHidden();
  // The notes chosen beside the file go on beside the copy.
  await expect(noted(page.locator("tickwave-view"))).toHaveText("1");
  // Another refusal has nothing to repair.
  await page.locator("#files").setInputFiles(sized("notes.txt", Buffer.from("words")));
  await expect(page.locator("#refused-name")).toHaveText("notes.txt");
  for (const id of ["#left", "#left-to", "#repair", "#stays"]) await expect(page.locator(id)).toBeHidden();
});

test("what a repaired copy lacks is said by its name; keeping what isn't saved downloads the copy and stays on the recording", async ({ page }) => {
  await page.goto(LINKED);
  await page.locator('tickwave-view [part="plot"]').press("Enter");
  await addNote(page.locator("tickwave-view"), "Mine");
  let [yes, asked] = [false, 0];
  page.on("dialog", (d) => void (asked++, yes ? d.accept() : d.dismiss()));
  const mend = () => Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Repair a copy" }).click()]);
  // Its hand-written notes, bundled in it, end up in no copy.
  const cut = cutAt("identify-swd.bundle", -10);
  await page.locator("#files").setInputFiles(cut);
  await mend();
  await expect(start(page)).toBeHidden();
  await expect(page.locator("#save")).toBeVisible();
  expect([asked, await name(page).textContent()]).toEqual([1, "session50-cut"]);
  yes = true;
  await page.locator("#files").setInputFiles(cut);
  await mend();
  await expect(page.locator("#found p").first()).toHaveText("In cut-repaired.tickwave:");
  await expect(page.locator("#found li")).toHaveText([/^left out what the bundled hand-written file holds: first-wait, attach, /]);
  await expect(name(page)).not.toHaveText("session50-cut");
});

test("a recording cut off at its address is fetched whole only once the reader repairs it", async ({ page }) => {
  const cut = cutAt("identify-swd", 4700).buffer;
  const whole: boolean[] = [];
  await page.route("**/fixtures/cut-off.tickwave*", async (route) => {
    const r = /^bytes=(\d*)-(\d*)$/.exec(route.request().headers()["range"] ?? "");
    whole.push(r === null);
    if (!r) return route.fulfill({ status: 200, body: cut });
    const [from, to] = r[1] === "" ? [Math.max(0, cut.length - Number(r[2])), cut.length - 1] : [Number(r[1]), Math.min(r[2] === "" ? Infinity : Number(r[2]), cut.length - 1)];
    await route.fulfill({ status: 206, headers: { "content-range": `bytes ${from}-${to}/${cut.length}` }, body: cut.subarray(from, to + 1) });
  });
  await page.goto(`${PAGE}?src=fixtures/cut-off.tickwave`);
  await expect(page.locator("#refused-name")).toHaveText("cut-off.tickwave");
  await expect(page.locator("#left")).toBeHidden();
  expect(whole).not.toContain(true);
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Repair a copy" }).click()]);
  expect(whole.filter(Boolean)).toHaveLength(1);
  expect(readFileSync(await download.path()).equals(repaired(cut).bytes), "the copy is the CLI's").toBe(true);
  await expect(name(page)).toHaveText("cut-off-repaired");
});

test("one cut off before anything whole was written can't be repaired, and says why; in a list, one cut off says so", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(cutAt("identify-swd", 100));
  await expect(refused(page)).toHaveText("cut.tickwave is a tickwave recording cut off before its end, or still being written. It can't be repaired: the file holds no whole declaration.");
  await expect(page.locator("#repair")).toBeHidden();
  await page.locator("#files").setInputFiles([cutAt("identify-swd", 4700), sized("energy.tickwave", readFileSync("fixtures/energy.tickwave"))]);
  const row = page.locator("#pick-list button", { hasText: "cut.tickwave" });
  await expect(row.locator(".quiet")).toHaveText("Cut off before its end");
  await row.click();
  await expect(page.locator("#left .small.drawn")).toBeVisible();
  await page.getByRole("button", { name: "Back to the list" }).click();
  await expect(row).toBeVisible();
  await expect(page.locator("#repair")).toBeHidden();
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

const opened = (page: Page) => page.locator("#recent-list b");
const atAddress = (src: string, annotations = "") => `${PAGE}?${new URLSearchParams({ src, ...(annotations && { annotations }) })}`;
/** Opens the recording at `src` and waits until the page has kept it. */
async function openAt(page: Page, src: string, annotations = ""): Promise<void> {
  await page.goto(atAddress(src, annotations));
  await expect.poll(() => page.evaluate(() => (JSON.parse(localStorage.getItem("tickwave-recent") ?? "[]") as { src: string }[])[0]?.src)).toBe(src);
}

test("recordings opened by their addresses are listed the next time, the last first, and open with their sidecars; nothing is read for the list", async ({ page }) => {
  await openAt(page, "/fixtures/identify-swd.4k.tickwave", "/fixtures/identify-swd.annotations.toml");
  for (const f of ["uart", "energy", "spi", "energy", "i2c"]) await openAt(page, `/fixtures/${f}.tickwave`);
  // The one that is open isn't listed.
  await another(page);
  await expect(opened(page)).toHaveText(["energy.tickwave", "spi.tickwave", "uart.tickwave"]);
  await openAt(page, "/fixtures/identify-swd.4k.tickwave", "/fixtures/identify-swd.annotations.toml");
  const read: string[] = [];
  page.on("request", (r) => void (r.url().includes("/fixtures/") && read.push(basename(r.url()))));
  await page.goto(PAGE);
  await expect(opened(page)).toHaveText(["identify-swd.4k.tickwave", "i2c.tickwave", "energy.tickwave"]);
  await expect(page.locator("#recent-list .quiet").last()).toHaveText("30.0 ms, 6 channels");
  await expect(page.locator("#recent-list .small.drawn")).toHaveCount(3);
  await expect(page.locator("#examples .drawn")).toHaveCount(2);
  expect(read.filter((f) => !/^(identify-swd|session50-cut)\.tickwave$/.test(f))).toEqual([]);
  await opened(page).first().click();
  await expect(name(page)).toHaveText("identify-swd.4k");
  await expect(page.locator("tickwave-view")).toHaveAttribute("annotations", "/fixtures/identify-swd.annotations.toml");
  expect(new URL(page.url()).searchParams.get("src")).toBe("/fixtures/identify-swd.4k.tickwave");
});

test("one listed that is gone says so over what is open, and Clear the list forgets them all", async ({ page }) => {
  await page.route("**/fixtures/gone.tickwave", (route) => route.fulfill({ path: "fixtures/uart.tickwave" }));
  await openAt(page, "/fixtures/gone.tickwave");
  await page.unroute("**/fixtures/gone.tickwave");
  await openAt(page, "/fixtures/energy.tickwave");
  await another(page);
  await opened(page).click();
  await expect(refused(page)).toContainText("There's no file at ");
  await page.getByRole("button", { name: "Clear the list" }).click();
  await expect(page.locator("#recent")).toBeHidden();
  await expect(start(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(name(page)).toHaveText("A synthetic energy capture");
  await page.goto(PAGE);
  await expect(page.locator("#examples")).toBeVisible();
  await expect(page.locator("#recent")).toBeHidden();
});

test("the list has no example, no file from this computer and nothing tickwave open serves, and one that can't be read is empty", async ({ page }) => {
  const recent = page.locator("#recent");
  await page.addInitScript(() => addEventListener("tickwave-ready", (e) => (e.target as HTMLElement).classList.add("ready"), true));
  /** What is kept of the one that is open, once its picture would have been drawn. */
  const keptOf = async (called: string) => {
    await expect(name(page)).toHaveText(called);
    return page.locator("tickwave-view.ready").evaluate(async (v) => {
      const drawn = (customElements.get("tickwave-view") as unknown as Record<symbol, (src: string, width: number, height: number) => Promise<string>>)[Symbol.for("tickwave-view/small/1")];
      // Twice, as the first can overtake the page's own.
      for (let i = 0; i < 2; i++) await drawn(v.getAttribute("src")!, 600, 200);
      return localStorage.getItem("tickwave-recent");
    });
  };
  await page.goto(LINKED);
  expect(await keptOf("session50-cut")).toBeNull();
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  expect(await keptOf("A synthetic energy capture")).toBeNull();
  await page.goto(`${atAddress("/fixtures/uart.tickwave")}&local`);
  expect(await keptOf("uart")).toBeNull();
  await openAt(page, "/fixtures/uart.tickwave");
  await page.goto(PAGE);
  for (const [stored, listed] of [["{", 0], ["{}", 0], ['[null, 7, {"src": "a.tickwave"}, {"src": "b.tickwave", "annotations": null, "name": "b", "length": "1 s", "channels": 1, "picture": null}]', 1]] as const) {
    await page.evaluate((s) => localStorage.setItem("tickwave-recent", s), stored);
    await page.reload();
    await expect(page.locator("#examples .drawn"), stored).toHaveCount(2);
    await expect(recent.locator("li"), stored).toHaveCount(listed);
  }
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
