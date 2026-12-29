// What a page asks its decode worker, held until a test lets it go: the page then acts again before
// it hears of what it asked, every time, where a busy worker only lets it now and then. And whether
// the worker has answered all it was asked.

import { expect, type Page } from "@playwright/test";

interface Held {
  /** What waits to go, in order; null while nothing is held. */
  waiting: { readonly what: string; readonly send: () => void }[] | null;
  /** What is held, as `hold` names it; null for all of it. */
  only: readonly string[] | null;
  /** The ids of the requests not answered. */
  asked: Set<number>;
}

/** Sets a page up to be held, before it loads. */
export async function holdable(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const held: Held = ((window as unknown as { held: Held }).held = { waiting: null, only: null, asked: new Set() });
    const decoding = new WeakSet<Worker>();
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; key?: string; id?: number; item?: object | null; window?: { around?: object | null } }, ...rest: unknown[]) {
      if (m.op !== undefined && m.key?.startsWith("decoding-") && !decoding.has(this)) {
        decoding.add(this);
        this.addEventListener("message", (e: MessageEvent<{ id?: number }>) => e.data.id !== undefined && held.asked.delete(e.data.id));
      }
      if (decoding.has(this) && m.op !== "abort" && m.id !== undefined) held.asked.add(m.id);
      const send = () => post.call(this, m, ...rest);
      const what = `${m.op}${m.item ? " of an item" : ""}${m.window?.around ? " around" : ""}`;
      if (held.waiting && decoding.has(this) && m.op !== "abort" && (held.only?.includes(what) ?? true)) held.waiting.push({ what, send });
      else send();
    };
  });
}

/** Holds what the page asks its decode worker from here on, beside what is held already; with `only`, the
 * requests of those names alone: a request's `op`, "of an item" after it where it names one, and "around" where a card has
 * more decoded than the window. */
export const hold = (page: Page, ...only: string[]): Promise<void> =>
  page.evaluate((only) => {
    const { held } = window as unknown as { held: Held };
    Object.assign(held, { waiting: held.waiting ?? [], only: only.length > 0 ? only : null });
  }, only);

/** How many requests are held, or of those named `what`. */
export const waiting = (page: Page, what: string | null = null): Promise<number> =>
  page.evaluate((what) => (window as unknown as { held: Held }).held.waiting?.filter((w) => what === null || w.what === what).length ?? 0, what);

/** Lets the first held request named `what` go, the rest still held, and waits for its answer. */
export async function letGoOne(page: Page, what: string): Promise<void> {
  const asked = () => page.evaluate(() => (window as unknown as { held: Held }).held.asked.size - (window as unknown as { held: Held }).held.waiting!.length);
  await page.evaluate((what) => {
    const { waiting } = (window as unknown as { held: Held }).held;
    waiting!.splice(waiting!.findIndex((w) => w.what === what), 1)[0].send();
  }, what);
  await expect.poll(asked).toBe(0);
}

/** Lets go of what was held, in order, and holds nothing more. */
export const letGo = (page: Page): Promise<void> =>
  page.evaluate(() => {
    const held = (window as unknown as { held: Held }).held;
    const waited = held.waiting ?? [];
    held.waiting = null;
    for (const { send } of waited) send();
  });

/** Waits until the decode worker has answered all it was asked, and the page has asked no more on
 * hearing it. */
export const answered = (page: Page): Promise<void> =>
  expect.poll(() => page.evaluate(() => (window as unknown as { held: Held }).held.asked.size), { timeout: 20_000 }).toBe(0);
