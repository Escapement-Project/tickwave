// What a page asks its decode worker, held until a test lets it go: the page then acts again before
// it hears of what it asked, every time, where a busy worker only lets it now and then. And whether
// the worker has answered all it was asked.

import { expect, type Page } from "@playwright/test";

interface Held {
  /** What waits to go, in order; null while nothing is held. */
  waiting: (() => void)[] | null;
  /** The ids of the requests not answered. */
  asked: Set<number>;
}

/** Sets a page up to be held, before it loads. */
export async function holdable(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const held: Held = ((window as unknown as { held: Held }).held = { waiting: null, asked: new Set() });
    const decoding = new WeakSet<Worker>();
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; key?: string; id?: number }, ...rest: unknown[]) {
      if (m.op !== undefined && m.key?.startsWith("decoding-") && !decoding.has(this)) {
        decoding.add(this);
        this.addEventListener("message", (e: MessageEvent<{ id?: number }>) => e.data.id !== undefined && held.asked.delete(e.data.id));
      }
      if (decoding.has(this) && m.op !== "abort" && m.id !== undefined) held.asked.add(m.id);
      const send = () => post.call(this, m, ...rest);
      if (held.waiting && decoding.has(this)) held.waiting.push(send);
      else send();
    };
  });
}

/** Holds what the page asks its decode worker from here on. */
export const hold = (page: Page): Promise<void> => page.evaluate(() => void ((window as unknown as { held: Held }).held.waiting = []));

/** How many requests are held. */
export const waiting = (page: Page): Promise<number> => page.evaluate(() => (window as unknown as { held: Held }).held.waiting?.length ?? 0);

/** Lets go of what was held, in order, and holds nothing more. */
export const letGo = (page: Page): Promise<void> =>
  page.evaluate(() => {
    const held = (window as unknown as { held: Held }).held;
    const waited = held.waiting ?? [];
    held.waiting = null;
    for (const send of waited) send();
  });

/** Waits until the decode worker has answered all it was asked, and the page has asked no more on
 * hearing it. */
export const answered = (page: Page): Promise<void> =>
  expect.poll(() => page.evaluate(() => (window as unknown as { held: Held }).held.asked.size), { timeout: 20_000 }).toBe(0);
