// Decoders from WASM modules a reader loads from the list under the rows, on e2e/pages/view.html: what the
// list then offers, a module that gives none, and a recording whose sidecar names a decoder of one.
// The module is tickwave's own decoders under names of its own, built as external.spec.ts says.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { count, entry, openList } from "./shelf.ts";

const MODULE = "../crates/external/decoders/reference/target/wasm32-unknown-unknown/release/reference.wasm";
const FAULTS = "../crates/external/decoders/faults/target/wasm32-unknown-unknown/release/faults.wasm";
const SRC = "fixtures/identify-swd.tickwave";
const ID = /recording_id = "(.+)"/.exec(readFileSync("fixtures/identify-swd.annotations.toml", "utf8"))![1];

test.skip(![MODULE, SRC].every((f) => existsSync(f)), "needs the reference module");

const dialog = (view: Locator) => view.locator(".decoder-dialog");
const options = (view: Locator) => dialog(view).locator("[role=option] .label");
const notice = (view: Locator) => view.locator(".notice");

async function open(page: Page, query = ""): Promise<Locator> {
  // Firefox opens a chooser of its own where nothing listens, and none after it.
  page.on("filechooser", () => {});
  await page.goto(`/e2e/pages/view.html?open&editor&src=${SRC}${query}`);
  const view = page.locator("#v");
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());

async function openAdd(view: Locator): Promise<void> {
  await view.locator('[part~="add-row"]').click();
  await expect(dialog(view).locator("input.find")).toBeFocused();
}

/** "A decoder from a module…", the file `name` holding `buffer` picked. */
async function load(page: Page, view: Locator, name: string, buffer: Buffer): Promise<void> {
  const picking = page.waitForEvent("filechooser");
  await dialog(view).getByRole("button", { name: "A decoder from a module…" }).click();
  await (await picking).setFiles({ name, mimeType: "application/wasm", buffer });
}

const recipe = (view: Locator) => view.evaluate((v) => (v as HTMLElement & { recipe: string | null }).recipe);
/** The names of the decoded tracks. */
const tracks = (view: Locator) => view.locator(".track-name > button.name");

test("a module's decoders lead the list, and one joins the view", async ({ page }) => {
  const view = await open(page);
  await openAdd(view);
  const stands = () => Promise.all(["Shut", "A decoder from a module…"].map((name) => dialog(view).getByRole("button", { name }).boundingBox()));
  // Its list has loaded.
  await expect(options(view).first()).toBeVisible();
  const at = await stands();
  await load(page, view, "notes.wasm", Buffer.from("not a module"));
  await expect(dialog(view).locator(".status")).toContainText("Couldn't load notes.wasm: it is no module of WebAssembly");
  expect(await stands(), "nothing moved").toEqual(at);

  await dialog(view).locator("input.find").fill("jtag");
  await load(page, view, "reference.wasm", readFileSync(MODULE));
  await expect(dialog(view).locator(".status")).toHaveText(/^Loaded \d+ decoders from reference.wasm$/);
  await expect(options(view).first()).toHaveText("ref/swd");
  await expect(dialog(view).locator("input.find")).toBeFocused();
  await expect(dialog(view).locator("input.find")).toHaveValue("");
  await page.keyboard.press("Enter");
  await expect(dialog(view).locator(".top h2")).toHaveText("Add ref/swd");
  await dialog(view).getByRole("button", { name: "Put it on" }).click();
  await expect(tracks(view)).toHaveCount(1);
  // The id is the name's last part: a citation's parts end at a slash.
  expect(await recipe(view)).toMatch(/id = "swd"\ndecoder = "ref\/swd"/);

  // Its stacked decoders are offered on it.
  await openAdd(view);
  await dialog(view).locator("input.find").fill("ref adi");
  await expect(options(view).first()).toHaveText(/^ref\/adiv5 on /);
});

test("a recording whose decoder no module gives says so, and decodes once one is loaded", async ({ page }) => {
  const sidecar = `format = "tickwave-annotations/1.1"\nrecording_id = "${ID}"\n\n[[decode]]\nid = "wire"\ndecoder = "ref/swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "adi"\ndecoder = "ref/adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n`;
  await page.route("**/needs-module.annotations.toml", (r) => r.fulfill({ body: sidecar, contentType: "text/plain" }));
  const view = await open(page, "&annotations=needs-module.annotations.toml");
  await expect(notice(view)).toContainText("no decoder ref/swd of major version 1; no module loaded here has it");
  await expect(tracks(view)).toHaveCount(0);
  await view.evaluate((v) => {
    const w = window as unknown as { changed: number };
    w.changed = 0;
    v.addEventListener("tickwave-recipe", () => w.changed++);
  });

  await openAdd(view);
  await load(page, view, "reference.wasm", readFileSync(MODULE));
  await expect(tracks(view)).toHaveCount(2);
  await expect(notice(view)).toBeHidden();
  await page.keyboard.press("Escape");
  await settled(view);
  expect(await view.evaluate(() => (window as unknown as { changed: number }).changed), "no change of the reader's").toBe(0);

  // Built again, as its author would: it takes the place of the one before. A custom section
  // changes its bytes alone.
  await openAdd(view);
  await load(page, view, "reference.wasm", Buffer.concat([readFileSync(MODULE), Buffer.from([0, 2, 1, 0x78])]));
  await expect(dialog(view).locator(".status")).toHaveText(/^Loaded \d+ decoders from reference.wasm$/);
  await expect(options(view).filter({ hasText: /^ref\/swd$/ })).toHaveCount(1);
  await expect(tracks(view)).toHaveCount(2);
});

test("a page loads a module itself for the recordings it shows", async ({ page }) => {
  await page.route("**/external/reference.wasm", (r) => r.fulfill({ path: MODULE, contentType: "application/wasm" }));
  const view = await open(page);
  const names = await page.evaluate(async () => {
    const { loadDecoders } = (await import("/dist/tickwave.js" as string)) as { loadDecoders(m: Blob): Promise<readonly string[]> };
    return loadDecoders(await (await fetch("/external/reference.wasm")).blob());
  });
  expect(names).toContain("ref/uart");
  await view.evaluate((v) => {
    (v as HTMLElement & { recipe: string }).recipe = '[[decode]]\nid = "clock"\ndecoder = "ref/clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n';
  });
  await expect(tracks(view)).toHaveCount(1);
});

test("the foot marks a decoder that was stopped, and its list says why", async ({ page }) => {
  test.skip(!existsSync(FAULTS), "needs the module of faults");
  const view = await open(page);
  await openAdd(view);
  await load(page, view, "faults.wasm", readFileSync(FAULTS));
  await expect(dialog(view).locator(".status")).toHaveText(/^Loaded \d+ decoders? from faults.wasm$/);
  await page.keyboard.press("Escape");
  const table = (id: string, fault: string) => `[[decode]]\nid = "${id}"\ndecoder = "test/faulty"\nversion = 1\ninputs = { line = "SWCLK" }\nsettings = { fault = "${fault}" }\n`;
  await view.evaluate((v, r) => void ((v as HTMLElement & { recipe: string }).recipe = r), `${table("panics", "panic")}\n${table("fine", "none")}`);
  await expect(entry(view, "panics").locator(".halt")).toBeVisible({ timeout: 20_000 });
  await expect(entry(view, "panics")).toHaveAccessibleName(/: stopped at .*: its module failed$/);
  await expect(entry(view, "fine").locator(".halt")).toHaveCount(0);
  await openList(view, "panics");
  await expect(count(view)).toContainText("its module failed");
});
