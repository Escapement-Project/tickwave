// Answers of a view's workers held back, so a test sees what stands while they are awaited.

import type { Page } from "@playwright/test";

/** Holds what the page asks its workers from the `spared`th on, of each of `ops`, a count, cycle or
 * analog statistic from A to B unless said, until the function returned is called, which waits
 * until all of them are answered. */
export async function holdCounts(page: Page, ops = ["edgeCount", "cycles", "statistics"], spared = 0): Promise<() => Promise<void>> {
  const held = await page.evaluateHandle(([held, spared]) => {
    const post = Worker.prototype.postMessage;
    let let_ = () => {};
    const counts = new Promise<void>((resolve) => (let_ = resolve));
    const waiting = new Set<unknown>();
    const heard = new WeakSet<Worker>();
    let by = spared;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const msg = m as { op?: string; id?: unknown; requests?: { op?: string; id?: unknown }[] };
      const asked = (msg?.op === "batch" ? (msg.requests ?? []) : [msg]).filter((r) => held.includes(r?.op ?? ""));
      const send = () => (post as (...a: unknown[]) => void).call(this, m, ...rest);
      if (asked.length === 0 || by-- > 0) return send();
      for (const { id } of asked) waiting.add(id);
      if (!heard.has(this)) this.addEventListener("message", (e) => waiting.delete((e.data as { id?: unknown }).id));
      heard.add(this);
      void counts.then(send);
    };
    return {
      go: async () => {
        let_();
        // An answer may have the next question asked, so a turn has to pass with none left.
        do await new Promise((r) => setTimeout(r, 20));
        while (waiting.size > 0);
      },
    };
  }, [ops, spared] as const);
  return () => held.evaluate((h) => h.go());
}

/** Has each message to a worker wait while the page holds them, so that a change lands only when the
 * test lets it. */
export async function holdable(page: Page): Promise<{ hold(): Promise<void>; release(): Promise<void> }> {
  await page.addInitScript(() => {
    const w = window as unknown as { hold: Promise<void> | null; release: () => void };
    w.hold = null;
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const held = w.hold;
      const post = () => (send as (...a: unknown[]) => void).apply(this, args);
      if (held) void held.then(post);
      else post();
    } as Worker["postMessage"];
  });
  return {
    hold: () =>
      page.evaluate(() => {
        const w = window as unknown as { hold: Promise<void> | null; release: () => void };
        w.hold = new Promise<void>((r) => (w.release = () => ((w.hold = null), r())));
      }),
    release: () => page.evaluate(() => (window as unknown as { release: () => void }).release()),
  };
}
