// A file replaced on the server while it is read (`FileVersions`, bytes.ts): what an answer can show
// of it, on the page's own origin and on another, and that no read mixes the two versions. And one
// published again as it was, under another ETag and date: it is read on.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { HttpBytes, openFresh, type Fetch } from "../src/wasm/bytes.ts";
import type { FileTail } from "../src/wasm/client.ts";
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
  /** Its answer's body comes once this resolves. */
  slow?: Promise<void>;
  /** It answers with this status alone. */
  fails?: number;
}

const OLD = new Uint8Array(1000).fill(1);
const NEW = new Uint8Array(1000).fill(2);
const LONGER = new Uint8Array(1200).fill(2);
const SHORTER = new Uint8Array(300).fill(2);
const [MONDAY, TUESDAY] = ["Mon, 06 Jan 2025 00:00:00 GMT", "Tue, 07 Jan 2025 00:00:00 GMT"];

/** A server whose file can be replaced (`now`). `next` answers the requests after the one it is set
 * in, one each, before `now` does; `stale` those from the file's start that don't go past the
 * browser's cache, as Firefox keeps them. To a page on another origin, `site`, its answers
 * show Content-Length and Last-Modified, and any other header only where `exposed`. */
function server(now: Served, { site = false, exposed = false } = {}, given?: FileTail) {
  const log: { range: string; cache: RequestCache | undefined; signal: AbortSignal }[] = [];
  const s = { now, log, next: [] as Served[], stale: null as Served | null };
  const fetchFn: Fetch = async (_url, init) => {
    const range = new Headers(init.headers).get("range")!;
    log.push({ range, cache: init.cache, signal: init.signal! });
    const { file, etag, modified, whole, slow, fails } = range === "bytes=0-" && init.cache !== "reload" && s.stale ? s.stale : (s.next.shift() ?? s.now);
    if (fails) return new Response(null, { status: fails });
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
    const bytes = file.slice(...(whole ? [] : [from, to]));
    const late = slow && new ReadableStream<Uint8Array>({ start: (c) => slow.then(() => (c.enqueue(bytes), c.close())) });
    return new Response(none ? null : (late ?? bytes), { status: none ? 416 : whole ? 200 : 206, headers });
  };
  const reader = (f: Fetch) => new HttpBytes("https://files.example/r/f.tickwave", f, site ? "https://page.example" : undefined, given);
  return Object.assign(s, { bytes: reader(fetchFn), reader, fetchFn });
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
  ["published again", { file: OLD, etag: '"a"', modified: MONDAY }, { file: OLD, etag: '"b"', modified: TUESDAY }, {}],
  ["published again, on another origin", { file: OLD, etag: '"a"', modified: MONDAY }, { file: OLD, etag: '"b"', modified: TUESDAY }, SITE],
  ["published again, on a server that sends it whole", { file: OLD, modified: MONDAY }, { file: OLD, modified: TUESDAY, whole: true }, SITE],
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

/** What a server was asked since the last time: each range, its cache mode, and whether its answer
 * was stopped. */
const asked = (s: ReturnType<typeof server>) => s.log.splice(0).map((r) => [r.range, r.cache, r.signal.aborted]);

test("a changed file's end is asked for once, the old version leaves the browser's cache, and no later answer is downloaded", async () => {
  const s = server({ file: OLD, modified: MONDAY }, SITE);
  await s.bytes.tail(100);
  s.now = { file: NEW, modified: TUESDAY };
  asked(s);
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
  await new Promise((r) => setTimeout(r));
  assert.deepEqual(asked(s), [
    ["bytes=500-599", undefined, false],
    ["bytes=900-1000", "reload", false],
    ["bytes=0-", "reload", true],
    ["bytes=500-599", undefined, true],
  ]);
});

const FIRST: Served = { file: OLD, etag: '"a"', modified: MONDAY };
const AGAIN: Served = { file: OLD, etag: '"b"', modified: TUESDAY };

test("a file published again: its end is asked for once, by reads at once too, and either version is then taken", async () => {
  for (const where of [{}, SITE]) {
    const s = server(FIRST, where);
    await s.bytes.tail(100);
    s.now = AGAIN;
    asked(s);
    await Promise.all([s.bytes.read(500, 600), s.bytes.read(600, 700), s.bytes.read(700, 800)]);
    await s.bytes.read(300, 400);
    s.now = FIRST;
    await s.bytes.read(200, 300);
    assert.deepEqual(asked(s), [
      ["bytes=500-599", undefined, false],
      ["bytes=600-699", undefined, false],
      ["bytes=700-799", undefined, false],
      ["bytes=900-1000", "reload", false],
      ["bytes=300-399", undefined, false],
      ["bytes=200-299", undefined, false],
    ]);
  }
});

test("an answer that comes in once another read has settled its version asks nothing", async () => {
  const s = server(FIRST);
  await s.bytes.tail(100);
  let release = () => {};
  [s.now, s.next] = [AGAIN, [{ ...AGAIN, slow: new Promise((r) => (release = r)) }]];
  asked(s);
  const slow = s.bytes.read(500, 600);
  await s.bytes.read(600, 700);
  release();
  assert.equal((await slow).length, 100);
  assert.deepEqual(
    asked(s).map(([range]) => range),
    ["bytes=500-599", "bytes=600-699", "bytes=900-1000"],
  );
});

// As Chromium is, whose cache asks for a range by If-Range where it holds others of the old version.
test("a file published again and sent whole for a range isn't downloaded: the range is asked for again", async () => {
  const s = server(FIRST);
  await s.bytes.tail(100);
  [s.now, s.next] = [AGAIN, [{ ...AGAIN, whole: true }]];
  asked(s);
  assert.equal((await s.bytes.read(500, 600)).length, 100);
  assert.equal(s.bytes.whole, null);
  assert.deepEqual(asked(s), [
    ["bytes=500-599", undefined, true],
    ["bytes=900-1000", "reload", false],
    ["bytes=500-599", "reload", false],
  ]);
});

test("an answer older than the file's end that settles it is read again, and refused where that is no newer", async () => {
  const between: Served = { file: NEW, etag: '"b"', modified: TUESDAY };
  const latest: Served = { file: OLD, etag: '"c"', modified: "Wed, 08 Jan 2025 00:00:00 GMT" };
  const s = server(FIRST);
  await s.bytes.tail(100);
  [s.now, s.next] = [latest, [between]];
  assert.equal((await s.bytes.read(500, 600))[0], 1);
  s.next = [between, latest, between];
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
});

test("where the file's end doesn't come, the read fails for that, and the next one asks again", async () => {
  const s = server(FIRST);
  await s.bytes.tail(100);
  [s.now, s.next] = [AGAIN, [AGAIN, { file: OLD, fails: 503 }]];
  await assert.rejects(s.bytes.read(500, 600), { name: "TickwaveHttpError", message: "f.tickwave: HTTP 503" });
  assert.equal((await s.bytes.read(500, 600)).length, 100);
});

test("an empty file is no changed one", async () => {
  for (const where of [{}, SITE]) {
    const s = server({ file: new Uint8Array(0) }, where);
    await s.bytes.tail(100);
    await assert.rejects(s.bytes.read(0, 8), { name: "TickwaveHttpError", message: "f.tickwave: HTTP 416" });
  }
});

const file = readFileSync(new URL("../fixtures/identify-swd.4k.tickwave", import.meta.url));

/** `file` with a byte of its footer changed. */
const other = Uint8Array.from(file, (b, i) => (i === file.length - 40 ? b ^ 1 : b));

test("a reader given another's end of the file holds what it reads against it, and takes the versions found", async () => {
  for (const where of [{}, SITE]) {
    const viewer = server({ file, etag: '"a"', modified: MONDAY }, where);
    const r = await Opened.open(wasm(), viewer.bytes, 1024);
    viewer.now = { file, etag: '"b"', modified: TUESDAY };
    await r.edges(0, 0, r.info.length);
    const tail = r.tail()!;
    const seen = where === SITE ? [undefined, undefined] : ['"a"', '"b"'];
    assert.deepEqual([tail.size, tail.versions], [file.length, [{ etag: seen[0], modified: MONDAY }, { etag: seen[1], modified: TUESDAY }]]);
    const known = server({ file, etag: '"b"', modified: TUESDAY }, where, tail);
    await known.bytes.read(0, 8);
    assert.deepEqual(asked(known), [["bytes=0-7", undefined, false]]);
    const again = server({ file, etag: '"c"' }, {}, { ...tail, versions: [{ etag: '"a"' }] });
    assert.equal((await again.bytes.read(0, 8)).length, 8);
    const changed = server({ file: other, etag: '"c"' }, {}, { ...tail, versions: [{ etag: '"a"' }] });
    await assert.rejects(changed.bytes.read(0, 8), CHANGED);
  }
});

/** Opens the recording `s` serves, as the page's worker does. */
const open = (s: ReturnType<typeof server>) => openFresh((f) => Opened.open(wasm(), s.reader(f), 1024), s.fetchFn);

test("a recording published again since the browser kept its size opens, past the browser's cache", async () => {
  for (const now of [{ file, modified: TUESDAY }, { file: file.slice(), modified: TUESDAY }]) {
    const s = server(now, SITE);
    s.stale = { file: now.file === file ? file : new Uint8Array(file.length + 9), modified: MONDAY };
    const r = await open(s);
    assert.equal(r.info.length, 523583100);
    const n = file.length;
    assert.deepEqual(asked(s).slice(0, 4), [
      ["bytes=0-", undefined, true],
      [`bytes=${s.stale.file.length - 1024}-${s.stale.file.length - 1}`, undefined, true],
      ["bytes=0-", "reload", true],
      [`bytes=${n - 1024}-${n - 1}`, undefined, false],
    ]);
  }
});

test("a recording replaced as it opens opens as it is then, and one replaced again is refused", async () => {
  // Its end is read while it is half written, then its start once it is whole.
  const half: Served = { file: file.subarray(0, 4000), modified: MONDAY };
  const s = server({ file, modified: TUESDAY }, SITE);
  s.next = [half, half];
  assert.equal((await open(s)).info.length, 523583100);
  s.next = [half, half, { file, modified: TUESDAY }, { file, modified: TUESDAY }, half, half];
  await assert.rejects(open(s), CHANGED);
});
