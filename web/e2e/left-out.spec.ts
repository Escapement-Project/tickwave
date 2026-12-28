// A sidecar beside a recording with something wrong in it (ANNOTATIONS.md, "What a reader leaves
// out"), on e2e/pages/view.html: what breaks a rule is left out and named, and the rest shows.

import { test, expect } from "@playwright/test";
import { noted } from "./shelf.ts";

const ID = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326";
const head = (format = "1.3", id = ID) => `format = "tickwave-annotations/${format}"\nrecording_id = "${id}"\n`;
const NOTE = '\n[[annotation]]\nid = "note"\nstart = "1 ms"\nlabel = "A note"\nkind = "mark"\n';
// Volts and amps on one range.
const OVERLAY = '\n[[overlay]]\nscale = "shared"\ntraces = [{ channel = "V" }, { channel = "I" }]\n';
const GENERATED = `{"format":"tickwave-annotations/1","source":"g","recording_id":"${ID}"}\n{"id":"one","start":5000,"kind":"mark"}\n`;

for (const [what, text, says, of] of [
  ["a bad overlay", head() + OVERLAY + NOTE, "a shared scale takes channels of one unit", 1],
  ["an include that isn't there", `include = ["g.jsonl", "gone.jsonl"]\n${head()}${NOTE}`, "gone.jsonl: included but not provided", 2],
  ["two files of one generator", `include = ["g.jsonl", "again.jsonl"]\n${head()}${NOTE}`, 'again.jsonl: generator "g" has a file in the sidecar already, g.jsonl', 2],
  ["another format", head("2") + NOTE, 'the TOML file\'s format is "tickwave-annotations/2"', 0],
  ["another recording's id", head("1", ID.replace("d9a3", "0000")) + NOTE, "the TOML file is for blake3:0000", 0],
] as const) {
  test(`a sidecar with ${what} ${of > 0 ? "shows the rest" : "shows nothing"}, and says why`, async ({ page }) => {
    const serve = (name: string, body: string) => page.route(`**/fixtures/${name}`, (route) => route.fulfill({ status: 200, contentType: "text/plain", body }));
    await serve("wrong.annotations.toml", text);
    await serve("g.jsonl", GENERATED);
    await serve("again.jsonl", GENERATED);
    await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/energy.tickwave&annotations=fixtures/wrong.annotations.toml");
    const view = page.locator("#v");
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    await expect(view.locator(".notice")).toContainText(says);
    if (of > 0) await expect(noted(view)).toHaveText(String(of));
    else await expect(noted(view)).toHaveCount(0);
  });
}
