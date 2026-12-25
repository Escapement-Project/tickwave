// What every element on the page shares of a recording: one list of its bundled annotations, and how
// long it stays open.

import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { annotationsFor, annotationsFromText, bundledHandFor, bundledIn, infoFor, keepOpen, registerLoader, type BundledRead } from "../src/registry.ts";
import type { RecordingInfo, Source } from "../src/source.ts";

mock.timers.enable({ apis: ["setTimeout"] });
const tick = (ms: number) => mock.timers.tick(ms);

/** A recording at an address of its own, of `parts` spans, and what was asked of it. */
let n = 0;
function served(parts: readonly (readonly [number, number])[] | null) {
  const url = new URL(`http://x/${n++}.fake`);
  const log = { closed: 0, spans: [] as (readonly [number, number] | null)[], fail: false };
  const got = new Set<number>();
  registerLoader({
    accepts: (u) => u.href === url.href,
    source: () => ({ info: () => Promise.resolve({ length: 100 } as RecordingInfo), close: () => void log.closed++ }) as unknown as Source,
    annotations: () => Promise.resolve([]),
    annotationsText: () => Promise.resolve([]),
    bundledHand: () => Promise.resolve(null),
    bundledIn: (_u, _s, span) => {
      log.spans.push(span);
      if (log.fail) return Promise.reject(new Error("no"));
      parts?.forEach(([a, b], i) => (span === null || (a < span[1] && b > span[0])) && got.add(i));
      return Promise.resolve(parts && ({ annotations: [], problems: [], complete: got.size === parts.length } satisfies BundledRead));
    },
  });
  return { url, log };
}

const PARTS = [
  [0, 10],
  [10, 20],
  [20, 30],
] as const;

test("elements that ask for annotations already read share the one list, and nothing is read again", async () => {
  const { url, log } = served(PARTS);
  const [a, b] = await Promise.all([bundledIn(url, [0, 5]), bundledIn(url, [0, 5])]);
  assert.ok(a && a === b);
  assert.equal(await bundledIn(url, [1, 4]), a);
  assert.equal(await bundledIn(url, [0, 0]), a);
  assert.deepEqual(log.spans, [[0, 5]]);
  // Past what was read, and then between two reads that touch.
  const more = await bundledIn(url, [5, 12]);
  assert.notEqual(more, a);
  assert.equal(await bundledIn(url, [2, 11]), more);
  assert.deepEqual(log.spans, [[0, 5], [5, 12]]);
  const whole = await bundledIn(url, null);
  assert.ok(whole?.complete);
  assert.equal(await bundledIn(url, [25, 30]), whole);
  assert.equal(log.spans.length, 3);
});

test("a recording that bundles none is asked once, and a read that failed is asked for again", async () => {
  const none = served(null);
  assert.equal(await bundledIn(none.url, [0, 5]), null);
  assert.equal(await bundledIn(none.url, null), null);
  assert.equal(none.log.spans.length, 1);
  const { url, log } = served(PARTS);
  const first = await bundledIn(url, [0, 5]);
  log.fail = true;
  await assert.rejects(bundledIn(url, [12, 15]), /no/);
  assert.equal(await bundledIn(url, [0, 5]), first);
  log.fail = false;
  assert.ok(await bundledIn(url, [12, 15]));
  assert.deepEqual(log.spans, [[0, 5], [12, 15], [12, 15]]);
});

test("a recording closes 10 s after the last element that shows it lets it go", async () => {
  const { url, log } = served(PARTS);
  const [one, two] = [keepOpen(url), keepOpen(url)];
  const read = await bundledIn(url, null);
  one();
  one();
  tick(20_000);
  assert.equal(log.closed, 0, "another shows it still");
  two();
  tick(9_000);
  const again = keepOpen(url);
  tick(20_000);
  assert.equal(log.closed, 0, "shown again in time");
  assert.equal(await bundledIn(url, null), read);
  again();
  // Shown again and let go: the time counts from then.
  tick(6_000);
  keepOpen(url)();
  tick(9_000);
  assert.equal(log.closed, 0, "let go again 9 s ago");
  tick(1_000);
  assert.equal(log.closed, 1);
  assert.notEqual(await bundledIn(url, null), read, "its list went too");
});

test("what is read of a recording that no element shows leaves it closed", async () => {
  const reads = [infoFor, (u: URL) => bundledIn(u, [0, 0]), (u: URL) => annotationsFor(new URL("http://x/a.toml"), u), bundledHandFor, (u: URL) => annotationsFromText("", null, u)];
  for (const read of reads) {
    const { url, log } = served(PARTS);
    await read(url);
    await Promise.resolve();
    tick(10_000);
    assert.equal(log.closed, 1);
  }
});
