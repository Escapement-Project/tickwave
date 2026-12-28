// A sidecar with a great many problems, as a recording gets once a later version writes its channels:
// each is reported, in the page's time, and the notice changes for all of them together.

import { test, expect, type Page } from "@playwright/test";
import { noted } from "./shelf.ts";

/** fixtures/unavailable.tickwave's, whose channel E this version can't read. */
const RECORDING = "blake3:ea4051b21b9f0b885bfdf6015ebe2c615f344cb333790007b7acd94429428513";
const MANY = 5000;

/** A sidecar of `n` annotations on E, and one on D, which reads. */
const sidecar = (n: number) =>
  ['format = "tickwave-annotations/1"', `recording_id = "${RECORDING}"`, "[[annotation]]", 'id = "good"', 'channels = ["D"]', "start = 10", 'kind = "mark"', 'label = "good"']
    .concat(Array.from({ length: n }, (_, i) => `[[annotation]]\nid = "a${i}"\nchannels = ["E"]\nstart = ${i}\nlabel = "x"`))
    .join("\n");

async function serve(page: Page, n: number): Promise<void> {
  // By its path: the pages name it in their own addresses.
  await page.route((url) => url.pathname.endsWith("/many.annotations.toml"), (r) => r.fulfill({ status: 200, contentType: "text/plain", body: sidecar(n) }));
}

test("a view reports each of a sidecar's problems, and changes its notice once for them all", async ({ page }) => {
  const warned: string[] = [];
  page.on("console", (m) => m.type() === "warning" && warned.push(m.text()));
  await serve(page, MANY);
  await page.addInitScript(() => {
    const w = window as unknown as { errors: string[]; notices: number };
    [w.errors, w.notices] = [[], 0];
    document.addEventListener("tickwave-error", (e) => w.errors.push((e as CustomEvent<{ message: string }>).detail.message));
    // The view's notice, from before its first change.
    const attach = Element.prototype.attachShadow;
    Element.prototype.attachShadow = function (init) {
      const root = attach.call(this, init);
      if (this.localName === "tickwave-view") new MutationObserver((all) => (w.notices += all.filter((m) => (m.target as Element).className === "notice" && m.type === "childList").length)).observe(root, { subtree: true, childList: true });
      return root;
    };
  });
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/unavailable.tickwave&annotations=many.annotations.toml");
  const notice = page.locator('#v [part="notice"]');
  await expect(notice).toHaveText(`a0: names channel "E", which this version can't read (and ${MANY - 1} more problems; see the console)`);
  const { errors, notices } = await page.evaluate(() => ({ errors: (window as unknown as { errors: string[] }).errors, notices: (window as unknown as { notices: number }).notices }));
  expect(errors.length).toBe(MANY);
  expect(errors.at(-1)).toBe(`a${MANY - 1}: names channel "E", which this version can't read`);
  // Its clearing as the view loads, and the problems.
  expect(notices).toBeLessThanOrEqual(4);
  // A line each for the first, and the rest in one.
  await expect.poll(() => warned.length).toBe(101);
  expect(warned[0]).toBe(`<tickwave-view id="v">: a0: names channel "E", which this version can't read`);
  expect(warned[100].split("\n").length).toBe(MANY - 100 + 1);
  // The one that reads is kept.
  await expect(noted(page.locator("#v"))).toHaveText("1");
});

test("a view keeps a bundled sidecar's good annotations beside more problems than a call takes arguments", async ({ page }) => {
  await page.goto("/e2e/pages/view.html");
  await page.evaluate(async () => {
    const { registerLoader } = (await import("../../dist/tickwave.js" as string)) as typeof import("../src/index.ts");
    const good = { id: "good", start: 100, end: 200, label: "good", kind: "mark", channels: ["D"], paint: null, ref: null, measure: null, text: null, values: null } as unknown as import("../src/index.ts").Annotation;
    registerLoader({
      accepts: (u) => u.pathname.endsWith(".many"),
      source: () => ({
        info: async () => ({ title: "many", timebase: { num: 1e6, den: 1 }, length: 1000, bundled: true, channels: [{ kind: "digital", name: "D", end: 1000 }] }),
        prefetch: async () => undefined,
        overview: async () => null,
        edges: async () => ({ level: 0, ticks: Float64Array.of(300, 600) }),
        samples: async () => ({ first: 0, values: new Float64Array(0) }),
      }),
      bundledIn: async () => ({ annotations: [good], problems: Array.from({ length: 200_000 }, (_, i) => `n${i}: starts past the length`), complete: true }),
    });
    const v = Object.assign(document.createElement("tickwave-view"), { editor: true });
    v.id = "many";
    v.setAttribute("src", "/x.many");
    v.setAttribute("open", "");
    document.body.prepend(v);
  });
  const view = page.locator("#many");
  await expect(view.locator('[part="notice"]')).toHaveText("n0: starts past the length (and 199999 more problems; see the console)", { timeout: 20_000 });
  await expect(noted(view)).toHaveText("1");
});

test("the Open page lists the first of a sidecar's problems, and says how many more there are, all at once", async ({ page }) => {
  await serve(page, MANY);
  await page.addInitScript(() => {
    const w = window as unknown as { changes: number };
    w.changes = 0;
    new MutationObserver((all) => (w.changes += all.filter((m) => (m.target as Element).id === "problem").length)).observe(document, { subtree: true, childList: true });
  });
  await page.goto("/dist/site/open.html?src=../../fixtures/unavailable.tickwave&annotations=../../many.annotations.toml");
  const problem = page.locator("#problem");
  await expect(problem.locator("p").first()).toHaveText("The sidecar has problems, so the recording shows without what breaks a rule:");
  await expect(problem.locator("li")).toHaveCount(100);
  await expect(problem.locator("p").last()).toHaveText(`And ${MANY - 100} more.`);
  // The lead, the list and the last line, each put in once.
  expect(await page.evaluate(() => (window as unknown as { changes: number }).changes)).toBeLessThanOrEqual(5);
});
