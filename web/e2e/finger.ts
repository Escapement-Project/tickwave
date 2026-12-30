// A finger on a page: through Chromium's DevTools protocol, which makes the touches a phone does and
// scrolls with them. Firefox has no such way in here, and gets the mouse, whose drags the page takes
// alike; what only a finger does is tested in Chromium.

import type { Locator, Page } from "@playwright/test";

export type Spot = readonly [x: number, y: number];

export interface Finger {
  down(...at: readonly Spot[]): Promise<void>;
  move(...to: readonly Spot[]): Promise<void>;
  up(): Promise<void>;
}

export async function finger(page: Page): Promise<Finger> {
  if (page.context().browser()!.browserType().name() !== "chromium") {
    const { mouse } = page;
    return { down: async ([x, y]) => (await mouse.move(x, y), mouse.down()), move: ([x, y]) => mouse.move(x, y), up: () => mouse.up() };
  }
  const cdp = await page.context().newCDPSession(page);
  const send = async (type: "touchStart" | "touchMove" | "touchEnd", at: readonly Spot[]) => void (await cdp.send("Input.dispatchTouchEvent", { type, touchPoints: at.map(([x, y], id) => ({ x, y, id })) }));
  return { down: (...at) => send("touchStart", at), move: (...to) => send("touchMove", to), up: () => send("touchEnd", []) };
}

/** Goes from `from` by `dx` and `dy` in steps, the finger down before and after. */
export async function slide(f: Finger, [x, y]: Spot, dx: number, dy: number, steps = 6): Promise<void> {
  for (let k = 1; k <= steps; k++) await f.move([x + (dx * k) / steps, y + (dy * k) / steps]);
}

export async function drag(f: Finger, from: Spot, dx: number, dy: number): Promise<void> {
  await f.down(from);
  await slide(f, from, dx, dy);
  await f.up();
}

/** The middle of what `of` shows. */
export async function middle(of: Locator): Promise<Spot> {
  const b = (await of.boundingBox())!;
  return [b.x + b.width / 2, b.y + b.height / 2];
}

/** Of the controls that are whole on screen, those a finger reaches over less than 40 px of either way,
 * found point by point about the middle of each: its box, and what it reaches past that. The site's own
 * header is Escapement's, and the head of a sheet drags it as its handle does. */
export const small = (page: Page): Promise<string[]> =>
  page.evaluate(() => {
    const controls: HTMLElement[] = [];
    const gather = (root: Document | ShadowRoot) => {
      for (const e of root.querySelectorAll<HTMLElement>("*")) {
        if (e.shadowRoot) gather(e.shadowRoot);
        if (e.matches('button, a[href], input, select, textarea, summary, [role^=menuitem], [role=option], [role=slider]') && !e.closest("header")) controls.push(e);
      }
    };
    gather(document);
    const at = (x: number, y: number): Element | null => {
      let e = document.elementFromPoint(x, y);
      for (let n = e; n?.shadowRoot; e = n) if (!(n = n.shadowRoot.elementFromPoint(x, y)) || n === e) break;
      return e;
    };
    const part = (e: Element | null) => e?.closest(".foot, .shelf, .over, .corner, .scroll, .pop, .menu-list, .drop") ?? null;
    const out: string[] = [];
    for (const e of controls) {
      const labels = [...((e as HTMLInputElement).labels ?? [])];
      const own = (x: number, y: number) => {
        for (let n: Node | null = at(x, y); n; n = n.parentNode ?? (n as ShadowRoot).host ?? null) {
          if (n === e || labels.includes(n as HTMLLabelElement)) return true;
          if (controls.includes(n as HTMLElement)) return false;
        }
        return false;
      };
      const { left, top, right, bottom, width, height } = e.getBoundingClientRect();
      if (width === 0 || height === 0 || left < 0 || top < 0 || right > innerWidth || bottom > innerHeight || !e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      // Scrolled out of its box by an end.
      const cut = (n: Element | null): boolean => {
        if (!n) return false;
        const b = n.getBoundingClientRect();
        const { overflowX, overflowY } = getComputedStyle(n);
        const across = overflowX !== "visible" && (left < b.left - 1 || right > b.right + 1);
        const down = overflowY !== "visible" && (top < b.top - 1 || bottom > b.bottom + 1);
        return across || down || cut(n.parentElement);
      };
      if (cut(e.parentElement)) continue;
      // Something else lies over an end of it.
      const [x, y] = [left + width / 2, top + height / 2];
      if ([[x, top + 1], [x, bottom - 1], [left + 1, y], [right - 1, y]].some(([a, b]) => !own(a, b) && part(at(a, b)) !== part(e))) continue;
      const reach = (dx: number, dy: number) => {
        let n = 0;
        while (n < 60 && own(x + dx * (n + 1), y + dy * (n + 1))) n++;
        return n;
      };
      const [w, h] = [reach(-1, 0) + reach(1, 0) + 1, reach(0, -1) + reach(0, 1) + 1];
      if (w < 39 || h < 39) out.push(`${w} by ${h}: ${e.tagName.toLowerCase()}.${e.className} ${e.ariaLabel ?? e.textContent!.trim().slice(0, 40)}`);
    }
    return out;
  });
