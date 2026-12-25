// The elements in pages other people build: frameworks that set properties, scripts that run before
// the module, shadow roots, and a page that sets where a view stands while it loads.

import { test, expect, type Locator, type Page } from "@playwright/test";

type Span = { start: number; end: number };
type View = HTMLElement & { settled(): Promise<void>; setWindow(a: number | string, b: number | string): void; window: Span };

const PAGE = "/e2e/pages/host-page.html";
const SWD = "/fixtures/identify-swd.tickwave";
const ROLES = "/fixtures/roles.annotations.toml";

/** Opens a page of `body`, whose module script loads the elements after it is parsed. */
async function host(page: Page, body: string): Promise<void> {
  await page.route(`**${PAGE}`, (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><html lang="en"><meta charset="utf-8"><title>A host page</title>
        <script type="module" src="/dist/tickwave.js"></script><script type="module" src="/dist/tickwave-chart.js"></script><body>${body}</body></html>`,
    }),
  );
  await page.goto(PAGE);
}
const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const span = (view: Locator) => view.evaluate((v) => (v as View).window);

test("a property named as an attribute sets it, and undefined removes it, as React does", async ({ page }) => {
  await host(page, "");
  const wrong = await page.evaluate(async () => {
    const wrong: string[] = [];
    let set = 0;
    for (const tag of ["tickwave-view", "tickwave-inset", "tickwave-ref", "tickwave-chart"]) {
      await customElements.whenDefined(tag);
      for (const name of (customElements.get(tag) as unknown as { observedAttributes: string[] }).observedAttributes) {
        const el = document.createElement(tag) as unknown as HTMLElement & Record<string, unknown>;
        if (!(name in el)) continue;
        set++;
        const flag = typeof el[name] === "boolean";
        try {
          el[name] = flag ? true : "1 2";
          if (el.getAttribute(name) !== (flag ? "" : "1 2")) wrong.push(`${tag} ${name} is ${el.getAttribute(name)}`);
          for (let i = 0; i < 2; i++) {
            el[name] = undefined;
            if (el.hasAttribute(name)) wrong.push(`${tag} ${name} stays, ${el.getAttribute(name)}`);
          }
        } catch (e) {
          wrong.push(`${tag} ${name}: ${e}`);
        }
      }
    }
    return [`${set > 5}`, ...wrong];
  });
  expect(wrong).toEqual(["true"]);
});

test("a view takes undefined for any property as nothing given", async ({ page }) => {
  await host(page, `<tickwave-view id="v" src="${SWD}" annotations="${ROLES}" open></tickwave-view>`);
  const view = page.locator("#v");
  await settled(view);
  const said = await view.evaluate(async (v) => {
    const said: string[] = [];
    v.addEventListener("tickwave-error", (e) => said.push((e as CustomEvent<{ message: string }>).detail.message));
    let set = 0;
    for (let p = Object.getPrototypeOf(v); p !== HTMLElement.prototype; p = Object.getPrototypeOf(p))
      for (const [name, d] of Object.entries(Object.getOwnPropertyDescriptors(p))) {
        if (!d.set || name === "open") continue;
        set++;
        try {
          (v as unknown as Record<string, unknown>)[name] = undefined;
        } catch (e) {
          said.push(`${name}: ${e}`);
        }
      }
    await (v as View).settled();
    return [`${set > 8}`, ...said];
  });
  expect(said).toEqual(["true"]);
  await expect(view.locator('[part="notice"]')).toBeHidden();
});

test("an empty recipe takes a view's decoders away", async ({ page }) => {
  await host(page, `<tickwave-view id="v" src="/fixtures/decoding.bundle.tickwave" open></tickwave-view>`);
  const view = page.locator("#v");
  await settled(view);
  const decoders = () => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length);
  expect(await decoders()).toBeGreaterThan(0);
  await view.evaluate((v) => Object.assign(v, { recipe: "" }));
  await expect.poll(decoders).toBe(0);
});

test("what a script sets before the elements are defined holds, and can change", async ({ page }) => {
  await host(
    page,
    `<tickwave-view id="v" src="${SWD}"></tickwave-view>
    <script>const v = document.getElementById("v"); v.open = true; v.names = { SWCLK: "clock" }; v.window = { start: 1000, end: 5000 }; v.cursors = null;</script>`,
  );
  const view = page.locator("#v");
  await expect(view).toHaveAttribute("open", "");
  await settled(view);
  await expect(view.locator(".summary")).toContainText("clock");
  expect(await span(view)).toEqual({ start: 1000, end: 5000 });
  expect(await view.evaluate((v) => Object.keys(v).filter((k) => ["open", "names", "window", "cursors"].includes(k)))).toEqual([]);
  await view.evaluate((v) => Object.assign(v, { names: {}, open: false }));
  await expect(view).not.toHaveAttribute("open");
  await expect(view.locator(".summary")).toContainText("SWCLK");
});
