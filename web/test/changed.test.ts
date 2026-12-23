// A file replaced on the server while it is read (`FileVersion`, bytes.ts): what an answer can show
// of it, on the page's own origin and on another, and that no read mixes the two versions.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { HttpBytes, type Fetch, type Version } from "../src/wasm/bytes.ts";
import { Opened } from "../src/wasm/opened.ts";
import { wasm } from "../scripts/node-wasm.ts";

const CHANGED = { name: "TickwaveChanged", message: "f.tickwave changed on the server while it was read: reload the page" };

/** A file as a server holds it, with what it says of its version. */
interface Served {
  file: Uint8Array;
  etag?: string;
  modified?: string;
  /** It sends the file whole, whatever range is asked for. */
  whole?: boolean;
}

const OLD = new Uint8Array(1000).fill(1);
const NEW = new Uint8Array(1000).fill(2);
const LONGER = new Uint8Array(1200).fill(2);
const SHORTER = new Uint8Array(300).fill(2);
const [MONDAY, TUESDAY] = ["Mon, 06 Jan 2025 00:00:00 GMT", "Tue, 07 Jan 2025 00:00:00 GMT"];

/** A server whose file can be replaced (`now`). To a page on another origin, `site`, its answers
 * show Content-Length and Last-Modified, and any other header only where `exposed`. */
function server(now: Served, { site = false, exposed = false } = {}, known?: Version) {
  const log: { range: string; cache: RequestCache | undefined; signal: AbortSignal }[] = [];
  const s = { now, log };
  const fetchFn: Fetch = async (_url, init) => {
    const range = new Headers(init.headers).get("range")!;
    log.push({ range, cache: init.cache, signal: init.signal! });
    const { file, etag, modified, whole } = s.now;
    const n = file.length;
    const [, a, b] = /^bytes=(\d*)-(\d*)$/.exec(range)!;
    const from = a === "" ? Math.max(0, n - Number(b)) : Number(a);
    const to = a === "" || b === "" ? n : Math.min(Number(b) + 1, n);
    const none = !whole && from >= n;
    const headers = new Headers();
    if (modified) headers.set("last-modified", modified);
    if (!none) headers.set("content-length", String(whole ? n : to - from));
    if (!site || exposed) {
      if (etag) headers.set("etag", etag);
      if (!whole) headers.set("content-range", none ? `bytes */${n}` : `bytes ${from}-${to - 1}/${n}`);
    }
    return new Response(none ? null : file.slice(...(whole ? [] : [from, to])), { status: none ? 416 : whole ? 200 : 206, headers });
  };
  return Object.assign(s, { bytes: new HttpBytes("https://files.example/r/f.tickwave", fetchFn, site ? "https://page.example" : undefined, known) });
}

const SITE = { site: true };
const EXPOSED = { site: true, exposed: true };

for (const [what, before, after, where] of [
  ["its size", { file: OLD }, { file: LONGER }, {}],
  ["its size, on another origin that exposes Content-Range", { file: OLD }, { file: LONGER }, EXPOSED],
  ["its size, where the read lies past its new end", { file: OLD }, { file: SHORTER }, {}],
  ["a read past its new end, on another origin", { file: OLD }, { file: SHORTER }, SITE],
  ["its ETag", { file: OLD, etag: '"a"', modified: MONDAY }, { file: NEW, etag: '"b"', modified: MONDAY }, {}],
  ["its ETag, on another origin that exposes it", { file: OLD, etag: '"a"' }, { file: NEW, etag: '"b"' }, EXPOSED],
  ["a weak ETag", { file: OLD, etag: 'W/"a"' }, { file: NEW, etag: 'W/"b"' }, {}],
  ["its date", { file: OLD, modified: MONDAY }, { file: NEW, modified: TUESDAY }, {}],
  ["its date, where the weak ETag stays", { file: OLD, etag: 'W/"a"', modified: MONDAY }, { file: NEW, etag: 'W/"a"', modified: TUESDAY }, {}],
  ["its date, on another origin that hides the rest", { file: OLD, etag: '"a"', modified: MONDAY }, { file: NEW, etag: '"b"', modified: TUESDAY }, SITE],
  ["the size of the file sent whole", { file: OLD }, { file: LONGER, whole: true }, {}],
  ["the size of the file sent whole, on another origin", { file: OLD }, { file: LONGER, whole: true }, SITE],
  ["the date of the file sent whole", { file: OLD, modified: MONDAY }, { file: NEW, modified: TUESDAY, whole: true }, SITE],
] as [string, Served, Served, typeof SITE][]) {
  test(`a file replaced while it is read is refused by ${what}`, async () => {
    const s = server(before, where);
    assert.equal((await s.bytes.tail(100)).bytes[0], 1);
    assert.equal((await s.bytes.read(500, 600))[0], 1);
    s.now = after;
    await assert.rejects(s.bytes.read(600, 700), CHANGED);
    assert.equal(s.bytes.whole, null);
    // The old version back, as from another of the server's machines: the read is answered.
    s.now = before;
    assert.equal((await s.bytes.read(600, 700))[0], 1);
  });
}

for (const [what, before, after, where] of [
  ["the same strong ETag, with another date", { file: OLD, etag: '"a"', modified: MONDAY }, { file: OLD, etag: '"a"', modified: TUESDAY }, {}],
  ["the same ETag, weak where the server compresses", { file: OLD, etag: '"a"' }, { file: OLD, etag: 'W/"a"' }, {}],
  ["an ETag that only some answers carry", { file: OLD, modified: MONDAY }, { file: OLD, etag: '"a"', modified: MONDAY }, {}],
  ["the whole file, where it had sent a part", { file: OLD, etag: '"a"' }, { file: OLD, etag: '"a"', whole: true }, {}],
] as [string, Served, Served, typeof SITE][]) {
  test(`a file that hasn't changed is read on: ${what}`, async () => {
    const s = server(before, where);
    await s.bytes.tail(100);
    s.now = after;
    assert.equal((await s.bytes.read(600, 700)).length, 100);
    s.now = before;
    assert.equal((await s.bytes.read(700, 800)).length, 100);
  });
}

// What a reader can't see, it can't refuse: the size is the same, and nothing else is sent.
test("a file replaced by one of its size, on a server that sends no ETag and no date, isn't noticed", async () => {
  for (const where of [{}, SITE]) {
    const s = server({ file: OLD }, where);
    await s.bytes.tail(100);
    s.now = { file: NEW };
    assert.equal((await s.bytes.read(600, 700))[0], 2);
  }
});

test("of two reads under way as the file is replaced, the later version's is refused", async () => {
  const s = server({ file: OLD, modified: MONDAY });
  const [old, changed] = [s.bytes.read(0, 8), ((s.now = { file: NEW, modified: TUESDAY }), s.bytes.tail(100))];
  await assert.rejects(changed, CHANGED);
  assert.equal((await old)[0], 1);
});

test("an answer from another version isn't downloaded, and the browser's cache is renewed, once", async () => {
  const s = server({ file: OLD, modified: MONDAY }, SITE);
  await s.bytes.tail(100);
  s.now = { file: NEW, modified: TUESDAY, whole: true };
  s.log.length = 0;
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
  await new Promise((r) => setTimeout(r));
  assert.deepEqual(
    s.log.map((r) => [r.range, r.cache, r.signal.aborted]),
    [
      ["bytes=500-599", undefined, true],
      ["bytes=0-", "reload", true],
      ["bytes=500-599", undefined, true],
    ],
  );
});

test("an empty file is no changed one", async () => {
  for (const where of [{}, SITE]) {
    const s = server({ file: new Uint8Array(0) }, where);
    await s.bytes.tail(100);
    await assert.rejects(s.bytes.read(0, 8), { name: "TickwaveHttpError", message: "f.tickwave: HTTP 416" });
  }
});

const file = readFileSync(new URL("../fixtures/identify-swd.4k.tickwave", import.meta.url));

test("a reader given another's end of the file refuses a version other than the one that came from", async () => {
  for (const where of [{}, SITE]) {
    const viewer = server({ file, etag: '"a"', modified: MONDAY }, where);
    const tail = (await Opened.open(wasm(), viewer.bytes, 1024)).tail()!;
    assert.deepEqual([tail.size, tail.modified, tail.etag], [file.length, MONDAY, where === SITE ? undefined : '"a"']);
    const same = server({ file, etag: '"a"', modified: MONDAY }, where, tail);
    assert.equal((await same.bytes.read(0, 8)).length, 8);
    const other = server({ file, etag: '"b"', modified: TUESDAY }, where, tail);
    await assert.rejects(other.bytes.read(0, 8), CHANGED);
  }
});

test("a recording replaced as it opens says so, not that its footer is missing", async () => {
  // Its end is read while it is half written, then its start once it is whole.
  const s = server({ file: file.subarray(0, 4000), modified: MONDAY }, SITE);
  const tail = s.bytes.tail.bind(s.bytes);
  s.bytes.tail = async (n, signal) => {
    const t = await tail(n, signal);
    s.now = { file, modified: TUESDAY };
    return t;
  };
  await assert.rejects(Opened.open(wasm(), s.bytes, 1024), CHANGED);
});
