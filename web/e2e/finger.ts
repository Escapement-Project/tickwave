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
