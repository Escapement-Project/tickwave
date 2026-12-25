// A server or a network that loses a request, or stops in the middle of an answer: the read is made
// a second time, then fails, and either way the next one is asked for afresh. And an address that
// leads to another site, which refuses a read from the end.

import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { ASK_AGAIN_MS, HttpBytes, SILENT_MS, type Fetch } from "../src/wasm/bytes.ts";

const FILE = Uint8Array.from({ length: 100_000 }, (_, i) => (i * 7) & 255);
/** Its name holds a bare `%`, which does not decode. */
const URL_ = "https://files.example/r/f%.tickwave";

/** What a server does with a request: answers it, never answers, or sends half and stops. */
type Does = "answers" | "nothing" | "half" | "refuses";

/** A server that does with each request, in turn, what `does` says, and answers those after. It keeps
 * what each asked for, and whether it was stopped. */
function server(t: TestContext, does: Does[], { url = URL_, refuses = (_range: string): boolean => false } = {}) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const log: { range: string; cache: RequestCache | undefined; signal: AbortSignal }[] = [];
  const fetchFn: Fetch = (_url, init) => {
    const range = new Headers(init.headers).get("range")!;
    const what = refuses(range) ? "refuses" : (does.shift() ?? "answers");
    const signal = init.signal!;
    log.push({ range, cache: init.cache, signal });
    return new Promise((resolve, reject) => {
      signal.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
      if (what === "nothing") return;
      if (what === "refuses") return reject(new TypeError("Failed to fetch"));
      const [, a, b] = /^bytes=(\d*)-(\d*)$/.exec(range)!;
      const from = a === "" ? FILE.length - Number(b) : Number(a);
      const to = a === "" || b === "" ? FILE.length : Math.min(Number(b) + 1, FILE.length);
      const body = new ReadableStream<Uint8Array>({
        start(c) {
          signal.addEventListener("abort", () => c.error(new DOMException("aborted", "AbortError")));
          const bytes = FILE.slice(from, to);
          c.enqueue(what === "half" ? bytes.subarray(0, bytes.length >> 1) : bytes);
          if (what === "answers") c.close();
        },
      });
      const other = new URL(url).origin !== new URL(URL_).origin;
      const headers: Record<string, string> = { "content-length": String(to - from), ...(!other && { "content-range": `bytes ${from}-${to - 1}/${FILE.length}` }) };
      resolve(Object.defineProperty(new Response(body, { status: 206, headers }), "url", { value: url }));
    });
  };
  /** Lets `ms` pass, and what then comes land. */
  const pass = async (ms: number) => {
    t.mock.timers.tick(ms);
    for (let i = 0; i < 20; i++) await new Promise((r) => setImmediate(r));
  };
  return { log, pass, bytes: new HttpBytes(URL_, fetchFn, new URL(URL_).origin) };
}

/** `p`'s outcome as far as it is known: its value, its error, or that it still waits. */
function outcome<T>(p: Promise<T>) {
  const o: { value?: T; error?: Error } = {};
  p.then(
    (v) => (o.value = v),
    (e: Error) => (o.error = e),
  );
  return o;
}

test("a request with no answer is made a second time, past the browser's cache, and that answer is taken", async (t) => {
  const s = server(t, ["answers", "nothing"]);
  await s.bytes.tail(100);
  const read = outcome(s.bytes.read(0, 1000));
  await s.pass(ASK_AGAIN_MS - 1);
  assert.equal(s.log.length, 2);
  assert.deepEqual(read, {});
  await s.pass(1);
  assert.deepEqual(read.value, FILE.slice(0, 1000));
  assert.deepEqual(s.log.slice(1).map((r) => [r.range, r.cache, r.signal.aborted]), [
    ["bytes=0-999", undefined, true],
    ["bytes=0-999", "no-store", false],
  ]);
});

test("an answered read is asked for once, however long the reader then takes", async (t) => {
  const s = server(t, []);
  await s.bytes.tail(100);
  await s.bytes.read(0, 1000);
  await s.pass(10 * SILENT_MS);
  assert.equal(s.log.length, 2);
  assert.ok(s.log.every((r) => !r.signal.aborted));
});

test("a read that no answer comes to fails after a while, says so, and is read when asked for again", async (t) => {
  const s = server(t, ["answers", "nothing", "nothing"]);
  await s.bytes.tail(100);
  const read = outcome(s.bytes.read(0, 1000));
  await s.pass(ASK_AGAIN_MS);
  await s.pass(SILENT_MS - ASK_AGAIN_MS - 1);
  assert.deepEqual(read, {});
  await s.pass(1);
  assert.deepEqual([read.error?.name, read.error?.message], ["TickwaveNetworkError", "f%.tickwave: no answer from files.example for 30 s"]);
  assert.ok(s.log.slice(1).every((r) => r.signal.aborted));
  assert.deepEqual(await s.bytes.read(0, 1000), FILE.slice(0, 1000));
});

test("an answer that stops part way fails after a while, and is read when asked for again", async (t) => {
  const s = server(t, ["answers", "half"]);
  await s.bytes.tail(100);
  const read = outcome(s.bytes.read(0, 1000));
  // The time counts from the half that came.
  await s.pass(0);
  await s.pass(SILENT_MS - 1);
  assert.deepEqual(read, {});
  await s.pass(1);
  assert.deepEqual([read.error?.name, read.error?.message], ["TickwaveNetworkError", "f%.tickwave: files.example sent nothing more for 30 s"]);
  assert.ok(s.log[1].signal.aborted);
  assert.deepEqual(await s.bytes.read(0, 1000), FILE.slice(0, 1000));
});

test("one read the server never answers leaves the others be", async (t) => {
  const s = server(t, ["answers", "nothing", "answers", "nothing"]);
  await s.bytes.tail(100);
  const lost = outcome(s.bytes.read(0, 1000));
  assert.deepEqual(await s.bytes.read(2000, 3000), FILE.slice(2000, 3000));
  assert.deepEqual(lost, {});
});

test("a read stopped by whoever asked for it is stopped, both requests of it, and says nothing of the server", async (t) => {
  const s = server(t, ["answers", "nothing", "nothing"]);
  await s.bytes.tail(100);
  const stop = new AbortController();
  const read = outcome(s.bytes.read(0, 1000, stop.signal));
  await s.pass(ASK_AGAIN_MS);
  stop.abort();
  await s.pass(0);
  assert.equal(read.error?.name, "AbortError");
  assert.ok(s.log.slice(1).every((r) => r.signal.aborted));
});

test("an address on the page's own site that leads to another, which refuses a read from the end, is read from its start", async (t) => {
  const s = server(t, [], { url: "https://other.example/f.tickwave", refuses: (range) => range.startsWith("bytes=-") });
  assert.equal(s.bytes.otherOrigin, false);
  const { bytes, size } = await s.bytes.tail(100);
  assert.deepEqual([size, bytes], [FILE.length, FILE.slice(-100)]);
  // Known from then on, so that nothing goes there that takes a preflight.
  assert.equal(s.bytes.otherOrigin, true);
  assert.deepEqual(s.log.map((r) => r.range), ["bytes=-100", "bytes=0-", `bytes=${FILE.length - 100}-${FILE.length - 1}`]);
  assert.deepEqual(await s.bytes.read(0, 1000), FILE.slice(0, 1000));
});

test("where no request is answered at all, an open says so, and doesn't start over from the file's start", async (t) => {
  const s = server(t, ["nothing", "nothing", "nothing"]);
  const open = outcome(s.bytes.tail(100));
  await s.pass(ASK_AGAIN_MS);
  await s.pass(SILENT_MS);
  assert.equal(open.error?.message, "f%.tickwave: no answer from files.example for 30 s");
  assert.equal(s.log.length, 2);
});

test("where the network refuses every request, an open says so", async (t) => {
  const refused = server(t, ["refuses", "refuses"]);
  await assert.rejects(refused.bytes.tail(100), { name: "TickwaveNetworkError", message: "f%.tickwave: no answer from files.example (Failed to fetch)" });
});
