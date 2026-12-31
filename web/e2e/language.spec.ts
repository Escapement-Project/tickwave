// The page in a language that says each text in brackets (.github/scripts/words.py marked): what is
// kept from before is said in it too, and what goes into a file stays English.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { tickwaveCommand } from "../test/cli.ts";
import { inHead, list, openList, tool } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const MARKED: unknown = JSON.parse(execFileSync("python3", ["../.github/scripts/words.py", "marked"], { encoding: "utf8" }));

const speak = (page: Page, language = MARKED) => page.addInitScript((language) => void Object.assign(globalThis, { [Symbol.for("tickwave.language")]: language }), language);
/** Where what `button` downloads is. */
const saved = async (page: Page, button: Locator): Promise<string> => {
  const [d] = await Promise.all([page.waitForEvent("download"), button.click()]);
  return (await d.path())!;
};

test("a recording listed since before the language was chosen has its length and channels said in it", async ({ page }) => {
  await page.goto(`${PAGE}?src=/fixtures/energy.tickwave`);
  await expect.poll(() => page.evaluate(() => localStorage.getItem("tickwave-recent"))).toContain("energy.tickwave");
  await page.goto(PAGE);
  const facts = page.locator("#recent-list .quiet");
  await expect(facts).toHaveText("30.0 ms, 6 channels");
  await speak(page);
  await page.reload();
  await expect(facts).toHaveText("⟦30.0 ms, 6 channels⟧");
});

test("the workers say theirs in it, and a merge and a list are saved in English", async ({ page }) => {
  await speak(page);
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await expect(page.locator("#shown-name")).toHaveText("A synthetic energy capture");
  await page.locator("#add-files").setInputFiles("fixtures/identify-swd.bundle.tickwave");
  await expect(page.locator("#merge-note")).toHaveText(/^⟦What comes along: ⟦⟦5 notes⟧ on energy\.tickwave⟧; ⟦⟦\d+ notes⟧/);
  const merged = await saved(page, page.locator("#save"));
  const info = execFileSync(...tickwaveCommand("info", merged), { encoding: "utf8" });
  expect(info).toContain("7 channels");
  const bundled = (...name: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", merged, ...name], { encoding: "utf8" });
  const files = JSON.parse(bundled()) as string[];
  expect([info, ...files.map((f) => bundled(f))].join("\n")).not.toMatch(/[⟦⟧]/);
  const view = page.locator("tickwave-view");
  await view.evaluate((v) => void ((v as unknown as { selection: object }).selection = { start: 0, end: 120_000_000 }));
  await tool(view, "measure").click();
  await expect(list(view)).toContainText("⟦at A⟧");
  const table = readFileSync(await saved(page, list(view).getByRole("button", { name: "⟦Download the rows⟧" })), "utf8");
  expect(table).toContain("at A");
  expect(table).not.toMatch(/[⟦⟧]/);
});

test("the figure beside a list is the one chosen where two have one word, and a table has it in English", async ({ page }) => {
  await speak(page, { language: "de", texts: { least: "Grenze", most: "Grenze" } });
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  const view = page.locator("tickwave-view");
  await openList(view, "notes");
  await inHead(view, "beside").selectOption({ label: "V" });
  const figure = inHead(view, "figure");
  await expect(figure.locator("option")).toHaveText(["as it starts", "Grenze", "Grenze", "mean", "integral"]);
  const heads: string[] = [];
  for (const index of [1, 2]) {
    await figure.selectOption({ index });
    heads.push(readFileSync(await saved(page, list(view).getByRole("button", { name: "Download the rows" })), "utf8").split("\n")[0]);
  }
  expect(heads.map((h) => h.split("\t").at(-1))).toEqual(["V least (V)", "V most (V)"]);
});

test("the foot counts notes in the language's own form, and keeps the room of its widest", async ({ page }) => {
  const forms = { one: "заметка", few: "заметки", many: "заметок" };
  await speak(page, { language: "ru", texts: { notes: forms } });
  await page.goto(`${PAGE}?src=/fixtures/decoding.record.tickwave`);
  const notes = page.locator("tickwave-view").locator('[part~="foot-button"][data-key="notes"]');
  await expect(notes).toHaveText("696заметок");
  await expect(notes.locator("xpath=..").locator(".room .name")).toHaveText(Object.values(forms).reverse());
});

test("a decoder's flag goes back to the recording's in any language", async ({ page }) => {
  await speak(page);
  await page.goto(PAGE);
  const id = /blake3:\w+/.exec(execFileSync(...tickwaveCommand("info", "fixtures/uart.tickwave"), { encoding: "utf8" }))![0];
  const hand = Buffer.from(`format = "tickwave-annotations/1.1"\nrecording_id = "${id}"\n\n[[decode]]\nid = "uart"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { measure = true }\n`);
  await page.locator("#files").setInputFiles([{ name: "uart.tickwave", mimeType: "", buffer: readFileSync("fixtures/uart.tickwave") }, { name: "uart.annotations.toml", mimeType: "text/plain", buffer: hand }]);
  const view = page.locator("tickwave-view");
  await view.locator(".track-name > button.name").last().click();
  const form = view.locator(".decoder-dialog");
  const flag = form.getByRole("checkbox").first();
  await expect(flag).toBeChecked();
  await flag.uncheck();
  await expect(form.locator(".recorded")).toHaveText("⟦recording's: ⟦on⟧⟧");
  await form.locator('[data-key="form theirs"]').click();
  await expect(flag).toBeChecked();
});

test("a language with a blank, or with words that lack a part, says that text in English and opens a recording", async ({ page }) => {
  const [hint, find] = ["With {shift} it moves along, and with {command} it zooms", "find"];
  await speak(page, { language: "de", texts: { [hint]: "Mit {shift} wird verschoben", [find]: "", Close: "Schließen" } });
  await page.goto(`${PAGE}?src=/fixtures/energy.tickwave`);
  await expect(page.locator("tickwave-view").locator('[part~="foot-button"][data-key="find"]')).toContainText(find);
  await expect(page.locator("#settings .zoom-key")).toHaveText(/Ctrl|⌘/);
});
