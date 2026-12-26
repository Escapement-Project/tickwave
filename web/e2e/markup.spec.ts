// The markup the native viewer's Copy for a page gives, each row of testdata/view/markup.json, which
// the viewer writes the same, pasted into a page with the recording and its sidecar beside it: the
// phrase reads as written, and pointing at it opens an inset that draws the note or the item it cites.

import { readFileSync } from "node:fs";
import { test, expect } from "@playwright/test";

interface Row {
  args: { recording: string; sidecar?: string; cited: string; words: string };
  expect: string;
}
const table: { tests: { rows: Row[] }[] } = JSON.parse(readFileSync(new URL("../../testdata/view/markup.json", import.meta.url), "utf8"));
const rows = table.tests.flatMap((t) => t.rows);

/** What stands for a row's files where it makes their names up: a fixture, and a sidecar for it. */
const STAND = "identify-swd.tickwave";
const notes = (id: string) => `format = "tickwave-annotations/1"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[annotation]]
id = ${JSON.stringify(id)}
start = 377094557
end = 377140560
label = "The first read"
`;

for (const { args, expect: markup } of rows)
  test(`the markup for ${args.cited} of ${args.recording} shows it in a page`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const made = args.sidecar?.includes(" ") ?? false;
    const beside = (name: string) => `/pasted/${encodeURIComponent(name)}`;
    await page.route("**/pasted/**", async (route) => {
      const { pathname, origin } = new URL(route.request().url());
      if (pathname === "/pasted/page.html")
        return route.fulfill({ contentType: "text/html", body: `<!doctype html><meta charset="utf-8"><script type="module" src="/dist/tickwave.js"></script><p>Then ${markup}.</p>` });
      const name = decodeURIComponent(pathname.slice("/pasted/".length));
      if (name === args.sidecar && made) return route.fulfill({ contentType: "text/plain", body: notes(args.cited) });
      return route.continue({ url: `${origin}/fixtures/${made && name === args.recording ? STAND : name}` });
    });
    const asked: string[] = [];
    page.on("request", (r) => asked.push(new URL(r.url()).pathname));
    await page.goto("/pasted/page.html");
    const ref = page.locator("tickwave-ref");
    await expect(page.locator("p")).toHaveText(`Then ${args.words}.`);
    await expect(ref).toHaveText(args.words);
    await ref.hover();
    const inset = ref.locator("tickwave-inset");
    await expect(inset).toBeVisible();
    await inset.evaluate((i) => (i as unknown as { settled(): Promise<void> }).settled());
    await expect(inset.locator("canvas")).toBeVisible();
    // What an inset says where it can't show what it was given.
    await expect(inset.locator(".notice")).toHaveText("");
    await expect(inset.locator("figcaption")).not.toBeEmpty();
    if (args.sidecar) expect(asked).toContain(beside(args.sidecar));
  });
