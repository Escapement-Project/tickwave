// The page in a language that says each text in brackets (.github/scripts/words.py marked): what is
// kept from before is said in it too, and what goes into a file stays English.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { tickwaveCommand } from "../test/cli.ts";
import { list, tool } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const MARKED: unknown = JSON.parse(execFileSync("python3", ["../.github/scripts/words.py", "marked"], { encoding: "utf8" }));

const speak = (page: Page) => page.addInitScript((language) => void Object.assign(globalThis, { [Symbol.for("tickwave.language")]: language }), MARKED);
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
