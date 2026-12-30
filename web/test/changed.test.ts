// A file replaced on the server while it is read (`FileVersions`, bytes.ts): what an answer can show
// of it, on the page's own origin and on another, and that no read mixes two files. And one that
// stays as it is under other ETags and dates, published again or from several machines: it is read on.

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
  /** Its answer's body stops after this many bytes, whatever its headers say. */
  stops?: number;
}

const OLD = new Uint8Array(1000).fill(1);
const NEW = new Uint8Array(1000).fill(2);
const LONGER = new Uint8Array(1200).fill(2);
const SHORTER = new Uint8Array(300).fill(2);
const [MONDAY, TUESDAY] = ["Mon, 06 Jan 2025 00:00:00 GMT", "Tue, 07 Jan 2025 00:00:00 GMT"];

/** A server whose file can be replaced (`now`). `next` answers the requests after the one it is set
 * in, one each, before `now` does, and `machine` in its place where it is set, given how many came
 * before. `stale` answers those from the file's start that don't go past the browser's cache, as
 * Firefox keeps them, and a read from the end that doesn't asks for where a file of `endOf` bytes
 * has its end, as Chromium does where its cache holds some of one. To a page on another origin, `site`, its answers
 * show Content-Length and Last-Modified, and any other header only where `exposed`. */
function server(now: Served, { site = false, exposed = false } = {}, given?: FileTail) {
  const log: { range: string; cache: RequestCache | undefined; signal: AbortSignal }[] = [];
  const s = { now, log, next: [] as Served[], machine: null as ((n: number) => Served) | null, stale: null as Served | null, endOf: 0 };
  let n0 = 0;
  const fetchFn: Fetch = async (_url, init) => {
    const range = new Headers(init.headers).get("range")!;
    log.push({ range, cache: init.cache, signal: init.signal! });
    const { file, etag, modified, whole, slow, fails, stops } = range === "bytes=0-" && init.cache !== "reload" && s.stale ? s.stale : (s.next.shift() ?? s.machine?.(n0++) ?? s.now);
    if (fails) return new Response(null, { status: fails });
    const n = file.length;
    const old = s.endOf > 0 && init.cache !== "reload" ? /^bytes=-(\d+)$/.exec(range) : null;
    const [, a, b] = /^bytes=(\d*)-(\d*)$/.exec(old ? `bytes=${s.endOf - Number(old[1])}-${s.endOf - 1}` : range)!;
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
    const bytes = file.slice(...(whole ? [] : [from, to])).slice(0, stops);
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
    assert.ok(s.bytes.whole === null, "kept whole");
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
  await s.bytes.tail(100);
  const [old, changed] = [s.bytes.read(0, 8), ((s.now = { file: NEW, modified: TUESDAY }), s.bytes.read(8, 16))];
  await assert.rejects(changed, CHANGED);
  assert.equal((await old)[0], 1);
});

/** What a server was asked since the last time: each range, its cache mode, and whether its answer
 * was stopped. */
const asked = (s: ReturnType<typeof server>) => s.log.splice(0).map((r) => [r.range, r.cache, r.signal.aborted]);

/** Waits until a server has been asked `n` times since `asked`, or for the time a test may take. */
const sent = async (s: ReturnType<typeof server>, n: number) => {
  for (let i = 0; s.log.length < n && i < 200; i++) await new Promise((r) => setTimeout(r));
};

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

/** Longer than what is kept of a file sent whole without asking twice. */
const BIG = new Uint8Array(100_000).fill(1);

// As Chromium is, whose cache asks for a range by If-Range where it holds others of the old version.
test("a file sent whole for a range isn't downloaded: the range is asked for again, past the browser's cache", async () => {
  for (const now of [AGAIN, FIRST]) {
    const s = server({ ...FIRST, file: BIG });
    await s.bytes.tail(100);
    [s.now, s.next] = [{ ...now, file: BIG }, [{ ...now, file: BIG, whole: true }]];
    asked(s);
    assert.equal((await s.bytes.read(500, 600)).length, 100);
    assert.ok(s.bytes.whole === null, "kept whole");
    assert.deepEqual(asked(s), [
      ["bytes=500-599", undefined, true],
      ["bytes=500-599", "reload", false],
      ...(now === AGAIN ? [["bytes=99900-100000", "reload", false]] : []),
    ]);
  }
});

test("a file sent whole again is kept, and is the file read where its end is, whatever it comes under", async () => {
  for (const where of [{}, SITE]) {
    const s = server({ ...FIRST, file: BIG, whole: true }, where);
    assert.equal((await s.bytes.tail(100)).size, BIG.length);
    assert.equal((await s.bytes.read(500, 600)).length, 100);
    assert.equal(asked(s).length, 2);
    const given = { from: 99_000, bytes: BIG.subarray(99_000), size: BIG.length, versions: [{ etag: '"a"', modified: MONDAY }] };
    const again = server({ ...AGAIN, file: BIG, whole: true }, where, given);
    assert.equal((await again.bytes.read(500, 600)).length, 100);
    assert.ok(again.bytes.whole);
    const changed = server({ ...AGAIN, file: new Uint8Array(BIG.length).fill(2), whole: true }, where, given);
    await assert.rejects(changed.bytes.read(500, 600), CHANGED);
    assert.ok(changed.bytes.whole === null, "kept whole");
  }
});

/** A generator of numbers in [0, 1), the same each run. */
function random(seed: number): () => number {
  let x = (seed * 2654435761) >>> 0 || 1;
  return () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    x >>>= 0;
    return x / 2 ** 32;
  };
}

/** Machine `i`'s copy of `file`, under an ETag and a date of its own. */
const copy = (i: number, file = OLD): Served => ({ file, etag: `"${i}"`, modified: new Date(Date.UTC(2025, 0, 6, 0, 0, i)).toUTCString() });

test("copies on several machines, each under its own ETag and date, are read on, however the machines take turns", async () => {
  for (const where of [{}, SITE]) {
    for (const machines of [2, 3, 4]) {
      for (let seed = 0; seed < 60; seed++) {
        const next = random(seed);
        const s = server(copy(0), where);
        s.machine = (n) => copy(seed === 0 ? n % machines : Math.floor(next() * machines));
        await s.bytes.tail(100);
        for (let at = 0; at < 800; at += 80) await Promise.all([s.bytes.read(at, at + 40), s.bytes.read(at + 40, at + 80)]);
        // Once each machine's version is known, a read is one request.
        assert.ok(s.log.length < 120, `${s.log.length} requests, seed ${seed}`);
      }
    }
  }
});

test("while one machine of several has another file of the size, a read brings the first file's bytes or is refused", async () => {
  let [read, refused] = [0, 0];
  for (const where of [{}, SITE]) {
    for (let seed = 1; seed < 400; seed++) {
      const next = random(seed);
      const s = server(copy(0), where);
      await s.bytes.tail(100);
      s.machine = () => {
        const i = Math.floor(next() * 3);
        return copy(i, i === 2 ? NEW : OLD);
      };
      for (let at = 0; at < 800; at += 80) {
        const got = await s.bytes.read(at, at + 80).catch((e: Error) => e);
        if (got instanceof Error) {
          assert.equal(got.name, "TickwaveChanged");
          refused++;
        } else {
          assert.ok(got.every((b) => b === 1), `another file's bytes, seed ${seed}`);
          read++;
        }
      }
    }
  }
  assert.ok(read > 1000 && refused > 1000, `${read} read, ${refused} refused`);
});

for (const [what, tag] of [
  ["that never repeats", (n: number) => `"${n}"`],
  ["made of each answer's bytes", (_n: number, range: string) => `W/"${range}"`],
] as const) {
  test(`a file under an ETag ${what} is read on, each read by one look at its end, until it is replaced`, async () => {
    const s = server({ file: OLD });
    let n = 0;
    const plain = s.fetchFn;
    const bytes = s.reader(async (u, i) => {
      const res = await plain(u, i);
      const headers = new Headers(res.headers);
      headers.set("etag", tag(n++, new Headers(i.headers).get("range")!));
      return new Response(res.body, { status: res.status, headers });
    });
    await bytes.tail(100);
    for (let at = 0; at < 800; at += 100) assert.equal((await bytes.read(at, at + 100))[0], 1);
    asked(s);
    assert.equal((await bytes.read(800, 850))[0], 1);
    assert.deepEqual(asked(s).map(([range]) => range), ["bytes=800-849", "bytes=900-1000"]);
    // An end asked for before an answer came says nothing of it.
    let release = () => {};
    s.next = [{ file: OLD }, { file: OLD, slow: new Promise((r) => (release = r)) }];
    asked(s);
    const before = bytes.read(800, 850).catch(() => {});
    await sent(s, 2);
    s.now = { file: NEW };
    const after = assert.rejects(bytes.read(850, 900), CHANGED);
    await sent(s, 4);
    release();
    await Promise.all([after, before]);
    // From then on no end makes up for an unknown version.
    s.machine = (n) => ({ file: n % 2 === 0 ? NEW : OLD });
    for (let i = 0; i < 2; i++) await assert.rejects(bytes.read(850, 900), CHANGED);
  });
}

test("a machine with another file is found out by the last look at the end, where none before came from it", async () => {
  const s = server(FIRST);
  await s.bytes.tail(100);
  asked(s);
  // Answers and ends in turn: the twelfth end is the first from the machine that answers.
  s.machine = (n) => (n % 2 === 0 || n >= 23 ? { file: NEW, etag: '"b"', modified: TUESDAY } : FIRST);
  await assert.rejects(s.bytes.read(500, 600), CHANGED);
  assert.equal(asked(s).filter(([range]) => range === "bytes=900-1000").length, 12);
});

test("where the file's end doesn't come, the read fails for that, and the next one asks again", async () => {
  const s = server(FIRST);
  await s.bytes.tail(100);
  [s.now, s.next] = [AGAIN, [AGAIN, { file: OLD, fails: 503 }]];
  await assert.rejects(s.bytes.read(500, 600), { name: "TickwaveHttpError", message: "f.tickwave: HTTP 503" });
  assert.equal((await s.bytes.read(500, 600)).length, 100);
});

for (const [where, options] of [
  ["its own origin", {}],
  ["another origin", SITE],
] as const) {
  test(`an answer on ${where} that stops before the range it names is asked for again, past the browser's cache`, async () => {
    const s = server({ file: OLD, etag: '"a"' }, options);
    await s.bytes.tail(100);
    asked(s);
    s.next = [{ file: OLD, etag: '"a"', stops: 150 }];
    assert.deepEqual(await s.bytes.read(700, 930), OLD.slice(700, 930));
    assert.deepEqual(
      asked(s).map(([range, cache]) => [range, cache]),
      [
        ["bytes=700-929", undefined],
        ["bytes=700-929", "reload"],
      ],
    );
    s.next = [
      { file: OLD, etag: '"a"', stops: 150 },
      { file: OLD, etag: '"a"', stops: 20 },
    ];
    await assert.rejects(s.bytes.read(600, 800), { name: "TickwaveNetworkError", message: "f.tickwave: asked for bytes 600 to 800, got 20" });
  });
}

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

test("a recording opens where the browser's cache holds the size or part of an older one, shorter, longer or as long", async () => {
  for (const old of [file.subarray(0, 4000), file, new Uint8Array(file.length + 900)]) {
    const other = server({ file, modified: TUESDAY }, SITE);
    other.stale = { file: old, modified: MONDAY };
    assert.equal((await open(other)).info.length, 523583100);
    const own = server({ file, etag: '"b"', modified: TUESDAY });
    own.endOf = old.length;
    assert.equal((await open(own)).info.length, 523583100);
    // The end it asked for wasn't the file's: it is asked for by its offsets.
    if (old.length < file.length) assert.deepEqual(own.log.slice(0, 2).map((r) => r.range), ["bytes=-1024", `bytes=${file.length - 1024}-${file.length - 1}`]);
  }
});

test("a server that takes a read from the end for one from the start is read by offsets", async () => {
  const s = server({ file });
  const plain = s.fetchFn;
  const bytes = s.reader((u, i) => {
    const suffix = /^bytes=-(\d+)$/.exec(new Headers(i.headers).get("range")!);
    return plain(u, suffix ? { ...i, headers: { Range: `bytes=0-${suffix[1]}` } } : i);
  });
  assert.equal((await Opened.open(wasm(), bytes, 1024)).info.length, 523583100);
});

test("a recording replaced as it opens opens as it is then, and one that never holds still is refused", async () => {
  // Its end is read while it is half written, then its start once it is whole.
  const half: Served = { file: file.subarray(0, 4000), modified: MONDAY };
  const s = server({ file, modified: TUESDAY }, SITE);
  s.next = [half, half];
  assert.equal((await open(s)).info.length, 523583100);
  const never = server({ file });
  never.machine = (n) => ({ file: file.subarray(0, 4000 + n) });
  await assert.rejects(open(never), CHANGED);
});

test("what doesn't open is opened twice, once past the browser's cache, but not where no answer or an error comes", async () => {
  const s = server({ file: new Uint8Array(5000) });
  await assert.rejects(open(s), { name: "TickwaveNotRecording" });
  assert.deepEqual(asked(s).filter(([range]) => range === "bytes=-1024").map(([, cache]) => cache), [undefined, "reload"]);
  const failing = server({ file, fails: 503 });
  await assert.rejects(open(failing), { name: "TickwaveHttpError" });
  assert.equal(asked(failing).length, 1);
});
